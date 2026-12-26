//! Exercise the real helper executable against only a temporary installation.
use std::{
    env, fs,
    io::{self, BufRead, Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
struct Holder(Child);
impl Drop for Holder {
    fn drop(&mut self) {
        drop(self.0.stdin.take()); // EOF lets the fixture exit normally.
        let _ = self.0.wait();
    }
}

fn main() -> io::Result<()> {
    let arg = env::args_os().nth(1).expect("helper path or --hold");
    if arg == "--hold" {
        println!("ready");
        io::stdout().flush()?;
        io::stdin().read_to_end(&mut Vec::new())?;
        return Ok(());
    }

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = env::temp_dir().join(format!("LiteRust shutdown {} {nonce}", std::process::id()));
    fs::create_dir(&dir)?;
    let dir = Fixture(dir);
    let target = dir.0.join("literust-browser.exe");
    let log = dir.0.join("close.log");
    let close = || Command::new(&arg).arg(&dir.0).arg(&log).status();

    assert_eq!(close()?.code(), Some(0), "fresh install");
    assert!(!target.exists(), "helper created an absent executable");
    fs::copy(env::current_exe()?, &target)?;
    let before = fs::read(&target)?;
    let mut holder = Holder(
        Command::new(&target)
            .arg("--hold")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?,
    );
    let mut ready = String::new();
    io::BufReader::new(holder.0.stdout.take().unwrap()).read_line(&mut ready)?;
    assert_eq!(ready.trim_end(), "ready");
    assert!(
        fs::OpenOptions::new().write(true).open(&target).is_err(),
        "fixture executable must be locked by its own process"
    );

    let result = close()?.code();
    assert!(
        holder.0.try_wait()?.is_none(),
        "helper killed a windowless process"
    );
    assert_eq!(
        result,
        Some(1),
        "helper reported a locked executable ready for replacement: {}",
        fs::read_to_string(&log)?
    );
    drop(holder);
    assert_eq!(
        close()?.code(),
        Some(0),
        "retry after graceful fixture exit"
    );
    assert_eq!(fs::read(&target)?, before, "probe changed executable bytes");
    println!(
        "PASS: fresh install, locked windowless process, unlocked retry and unchanged executable"
    );
    Ok(())
}
