//! Putting a key from the key store into a server's
//! `~/.ssh/authorized_keys` -- what `ssh-copy-id` does. The tab that does
//! it logs in like any other (the password is typed there), then runs
//! [`COMMAND`] instead of a shell (`connection::Worker::install_key`) and
//! closes once that's read.
//!
//! The command is fixed and never contains the key: the server's login
//! shell (`$SHELL -c`, which may be fish) parses it, so -- like
//! `sftp::edit::HASH_COMMAND` -- it holds no quotes or backslashes inside
//! its `sh -c '…'`, and the key comes over stdin. A line of the file that
//! already holds the key's base64 counts as having it (the comment and
//! options in front don't matter); otherwise it's appended, after a
//! line break if the file doesn't end with one. A new `~/.ssh` is 0700
//! and a new file 0600 (`umask 077`); existing ones keep their mode.

use super::keys::Key;
use crate::i18n::t;

/// Reads the key's base64 and then its whole line from stdin; says
/// `terminaal-key-present` or `terminaal-key-added` at the end, or fails
/// with what `mkdir`/the shell said. Login files that talk (bash reads
/// `.bashrc` for commands too) may put lines before that, hence a marker.
pub const COMMAND: &str = "sh -c 'umask 077; IFS= read -r b; IFS= read -r k; d=\"$HOME/.ssh\"; f=\"$d/authorized_keys\"; mkdir -p \"$d\" || exit 1; if [ -f \"$f\" ] && grep -qF -e \"$b\" \"$f\"; then echo terminaal-key-present; exit 0; fi; if [ -s \"$f\" ] && [ -n \"$(tail -c 1 \"$f\")\" ]; then echo >> \"$f\" || exit 1; fi; echo \"$k\" >> \"$f\" || exit 1; if command -v restorecon >/dev/null 2>&1; then restorecon -F \"$d\" \"$f\" >/dev/null 2>&1; fi; echo terminaal-key-added'";

const ADDED: &str = "terminaal-key-added";
const PRESENT: &str = "terminaal-key-present";

/// At most this much of the server's answer is read.
pub const MAX_OUTPUT: u64 = 64 * 1024;

/// A key on its way to a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyToInstall {
    /// Its name in the key store, for messages.
    pub name: String,
    /// The line for `authorized_keys`: type, base64 and -- if it's
    /// plain text -- the comment.
    pub line: String,
    /// The base64 alone: a line holding it means the key is there.
    blob: String,
}

impl KeyToInstall {
    /// The public half of `key`, from its `.pub` file, its private key
    /// file or the agent's copy in `keys.toml`.
    pub fn of(key: &Key) -> Result<Self, String> {
        let public = key.public_key()?;
        let mut bare = public.clone();
        bare.set_comment("");
        let bare = bare.to_openssh().map_err(|err| err.to_string())?;
        let bare = bare.trim().to_string();
        let blob = bare.split_whitespace().nth(1).ok_or_else(|| t!("keystore-no-source", name = &key.name))?.to_string();
        // `echo` in dash reads backslashes, and a line break would end
        // the line early: such a comment is left out -- it's only a label.
        let comment = public.comment().trim();
        let plain = comment.chars().all(|c| !c.is_control() && c != '\\');
        let line = if comment.is_empty() || !plain { bare } else { format!("{bare} {comment}") };
        Ok(Self { name: key.name.clone(), line, blob })
    }

    /// What [`COMMAND`] reads from stdin.
    pub fn input(&self) -> Vec<u8> {
        format!("{}\n{}\n", self.blob, self.line).into_bytes()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Added,
    /// It was there already; nothing changed.
    Present,
}

/// How [`COMMAND`] went, by its last word; `None` if it didn't get there.
pub fn outcome(output: &[u8]) -> Option<Outcome> {
    let text = String::from_utf8_lossy(output);
    let last = text.lines().map(str::trim_end).rfind(|line| !line.is_empty())?;
    if last.ends_with(ADDED) {
        Some(Outcome::Added)
    } else if last.ends_with(PRESENT) {
        Some(Outcome::Present)
    } else {
        None
    }
}

/// The end of what the server said, for a message in the tab: no control
/// characters (it's the server's text inside ours), a few lines at most.
pub fn server_said(output: &[u8]) -> String {
    const LINES: usize = 6;
    const CHARS: usize = 400;
    let text = String::from_utf8_lossy(output);
    let lines: Vec<String> = text
        .lines()
        .map(|line| line.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string())
        .filter(|line| !line.is_empty())
        .collect();
    let tail = lines[lines.len().saturating_sub(LINES)..].join("\n");
    match tail.char_indices().rev().nth(CHARS) {
        Some((cut, c)) => format!("…{}", &tail[cut + c.len_utf8()..]),
        None => tail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    const BLOB: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIHt8nHd3VbWq0y5mQ1nS0tW0jXyS3V1m8lXeyZqk3Jbd";

    fn key(comment: &str) -> KeyToInstall {
        let line = if comment.is_empty() { format!("ssh-ed25519 {BLOB}") } else { format!("ssh-ed25519 {BLOB} {comment}") };
        KeyToInstall { name: "Work".into(), line, blob: BLOB.into() }
    }

    fn home(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("terminaal-install-key-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Run [`COMMAND`] the way the server would, with `home` as `$HOME`
    /// and `prefix` said first (a login file that talks).
    fn run(home: &Path, key: &KeyToInstall, prefix: &str) -> Option<(Vec<u8>, bool)> {
        use std::io::Write;
        let mut sh = crate::sftp::session::tests::shell()?;
        let mut child = sh
            .arg("-c")
            .arg(format!("{prefix}{COMMAND}"))
            // Git for Windows' sh takes `C:/…` more readily than `C:\…`.
            .env("HOME", home.display().to_string().replace('\\', "/"))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&key.input()).unwrap();
        let output = child.wait_with_output().unwrap();
        let mut said = output.stdout;
        said.extend(output.stderr);
        Some((said, output.status.success()))
    }

    #[test]
    fn the_command_survives_any_login_shell() {
        let inner = COMMAND.strip_prefix("sh -c '").and_then(|rest| rest.strip_suffix('\'')).unwrap();
        // fish reads backslashes even in single quotes, csh `!`, and
        // `%` would be a token for RemoteCommand-style expansion.
        for c in ['\'', '\\', '!', '%', '\n'] {
            assert!(!inner.contains(c), "{c:?} in the command");
        }
    }

    #[test]
    fn creates_the_file_appends_and_finds_the_key_again() {
        let dir = home("fresh");
        let Some((said, ok)) = run(&dir, &key("me@laptop"), "") else { return };
        assert!(ok, "{}", String::from_utf8_lossy(&said));
        assert_eq!(outcome(&said), Some(Outcome::Added));
        let file = dir.join(".ssh/authorized_keys");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("ssh-ed25519 {BLOB} me@laptop\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join(".ssh")).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }

        // Once more: there already, whatever its comment -- and a login
        // file that talks first doesn't hide the answer.
        let (said, _) = run(&dir, &key("other comment"), "echo hello from bashrc; ").unwrap();
        assert_eq!(outcome(&said), Some(Outcome::Present));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("ssh-ed25519 {BLOB} me@laptop\n"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn appends_after_a_last_line_without_line_break() {
        let dir = home("append");
        std::fs::create_dir_all(dir.join(".ssh")).unwrap();
        let file = dir.join(".ssh/authorized_keys");
        std::fs::write(&file, "ssh-rsa AAAAB3Nza old").unwrap();
        let Some((said, _)) = run(&dir, &key(""), "") else { return };
        assert_eq!(outcome(&said), Some(Outcome::Added));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("ssh-rsa AAAAB3Nza old\nssh-ed25519 {BLOB}\n"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_it_cannot_write_to_fails_with_what_the_server_said() {
        use std::os::unix::fs::PermissionsExt;
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let dir = home("denied");
        let ssh = dir.join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o500)).unwrap();
        let (said, ok) = run(&dir, &key(""), "").unwrap();
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(!ok);
        assert_eq!(outcome(&said), None);
        assert!(server_said(&said).contains("authorized_keys"), "{}", server_said(&said));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_the_last_word_only() {
        assert_eq!(outcome(b"terminaal-key-added\n"), Some(Outcome::Added));
        assert_eq!(outcome(b"motd\nterminaal-key-present\n\n"), Some(Outcome::Present));
        // A login file that printed without a line break.
        assert_eq!(outcome(b"hiterminaal-key-added"), Some(Outcome::Added));
        assert_eq!(outcome(b"terminaal-key-added\nsh: error\n"), None);
        assert_eq!(outcome(b""), None);
    }

    #[test]
    fn what_the_server_said_is_plain_and_short() {
        assert_eq!(server_said(b"a\n\x1b[31mred\x1b[0m\n\n"), "a\n[31mred[0m");
        let many: String = (0..20).map(|i| format!("line {i}\n")).collect();
        assert_eq!(server_said(many.as_bytes()).lines().count(), 6);
        assert!(server_said("x".repeat(1000).as_bytes()).chars().count() <= 401);
    }

    #[test]
    fn keys_from_the_store_lose_comments_that_are_not_plain() {
        let dir = home("store");
        let path = dir.join("id_test");
        let public = super::super::keys::generate(&path, "me@laptop", "").unwrap();
        let stored = Key { name: "Work".into(), file: Some(path.display().to_string()), agent_key: None, generated: true };
        let install = KeyToInstall::of(&stored).unwrap();
        assert_eq!(install.line, public.to_openssh().unwrap());
        assert!(install.line.ends_with(" me@laptop"));
        assert_eq!(String::from_utf8(install.input()).unwrap(), format!("{}\n{}\n", install.blob, install.line));

        let mut odd = public.clone();
        odd.set_comment("a\\b");
        let agent = Key { name: "Agent".into(), file: None, agent_key: Some(odd.to_openssh().unwrap()), generated: false };
        let install = KeyToInstall::of(&agent).unwrap();
        assert_eq!(install.line.split(' ').count(), 2, "{}", install.line);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
