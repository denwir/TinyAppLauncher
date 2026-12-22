use crate::placement::{self, Slot};
use applauncher::WidgetPlacement;
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const FLAG: &str = "--placement-worker";
const LIMIT: Duration = Duration::from_secs(2);
pub(super) type Proof = Result<(Slot, i32), String>;

pub(super) fn run_worker(args: &[String]) -> bool {
    if args.first().is_none_or(|arg| arg != FLAG) {
        return false;
    }
    if let [_, placement, owner] = args {
        if let (Ok(placement), Ok(owner)) = (serde_json::from_str(placement), owner.parse::<u32>())
        {
            let result = placement::probe_for(placement, owner);
            let _ = serde_json::to_writer(std::io::stdout().lock(), &result);
            let _ = std::io::stdout().flush();
        }
    }
    true
}

pub(super) fn probe(placement: WidgetPlacement) -> Proof {
    let started = Instant::now();
    let exe = std::env::current_exe().map_err(|_| "worker-executable")?;
    let placement = serde_json::to_string(&placement).map_err(|_| "worker-argument")?;
    let child = Command::new(exe)
        .args([FLAG, &placement, &std::process::id().to_string()])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "worker-start")?;
    read_proof(child, started + LIMIT)
}

fn read_proof(mut child: std::process::Child, deadline: Instant) -> Proof {
    loop {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("timeout".into());
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err("worker-exit".into()),
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("worker-wait".into());
            }
        }
    }
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .ok_or("worker-output")?
        .take(256)
        .read_to_end(&mut bytes)
        .map_err(|_| "worker-output")?;
    decode(&bytes)
}

fn decode(bytes: &[u8]) -> Proof {
    match serde_json::from_slice::<Proof>(bytes) {
        Ok(Ok(((x, y, w, h), dpi)))
            if w > 0
                && h > 0
                && (72..=960).contains(&dpi)
                && x.checked_add(w).is_some()
                && y.checked_add(h).is_some() =>
        {
            Ok(((x, y, w, h), dpi))
        }
        Ok(Err(reason))
            if !reason.is_empty()
                && reason
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte == b'-') =>
        {
            Err(reason)
        }
        _ => Err("worker-proof".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "spawned as an isolated fixture by the deadline test"]
    fn blocked_worker_fixture() {
        std::thread::sleep(Duration::from_secs(10));
    }

    #[test]
    fn expired_deadline_stops_the_worker_and_rejects_its_proof() {
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "native::probe_process::tests::blocked_worker_fixture",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let started = Instant::now();
        assert_eq!(
            read_proof(child, started + Duration::from_millis(100)),
            Err("timeout".into())
        );
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn invalid_worker_output_cannot_provide_a_slot() {
        assert!(decode(b"").is_err());
        assert!(decode(br#"{"Ok":[[2147483647,0,1,1],96]}"#).is_err());
        assert_eq!(
            decode(br#"{"Ok":[[-100,0,24,24],96]}"#),
            Ok(((-100, 0, 24, 24), 96))
        );
    }

    #[test]
    fn worker_preserves_diagnostic_rejections() {
        assert_eq!(
            decode(br#"{"Err":"automation-tree"}"#),
            Err("automation-tree".into())
        );
        assert_eq!(
            decode(br#"{"Err":"foreground-transition"}"#),
            Err("foreground-transition".into())
        );
        assert_eq!(
            decode(br#"{"Err":"fake result"}"#),
            Err("worker-proof".into())
        );
    }
}
