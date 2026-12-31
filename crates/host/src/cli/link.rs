//! The link that makes `nesso` a command of the terminal, since an app keeps its program inside its
//! own folder. What isn't a link to Nesso is never touched.

#[cfg(windows)]
pub mod windows;

use crate::{
    Error,
    storage::{chosen_folder, data_folder},
};
use std::{
    env,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

/// On everyone's `PATH` on macOS, but normally only an administrator can write there.
const SHARED: &str = "/usr/local/bin";

const NAME: &str = "nesso";

/// Puts a link at `$1` to `$3`, or none if that is empty, in place of the one to `$2`, or of nothing
/// if that is empty. If something else is there now, it stays. It can run as administrator.
const CHANGE: &str = r#"
set -e
PATH=/usr/bin:/bin
[ "$(readlink "$1")" = "$2" ] || exit 0
if [ -L "$1" ]; then rm "$1"; elif [ -e "$1" ]; then exit 0; fi
[ -z "$3" ] || { mkdir -p "$(dirname "$1")" && ln -s "$3" "$1"; }
"#;

/// Runs its arguments with `sh -c`, once the person has given the password to macOS.
const AS_ADMINISTRATOR: &str = r#"
on run argv
    set typed to "/bin/sh -c"
    repeat with part in argv
        set typed to typed & space & quoted form of part
    end repeat
    do shell script typed with administrator privileges
end run
"#;

/// What is there now, where the link goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Missing,
    /// To the program that is running, and what the link says.
    Here(PathBuf),
    /// To another Nesso, or to one that was moved or deleted.
    Elsewhere(PathBuf),
    /// Something else and, if it is a link, where it leads.
    Foreign(Option<PathBuf>),
    /// This program can't have one. Until the person moves an app they downloaded, macOS runs it
    /// from a folder that changes each time.
    Unmoved,
}

/// Where the link goes. For data in any place but the real one it is `bin` beside them, so a trial
/// never touches the terminal of the person. None where Nesso doesn't make it yet.
pub fn folder(data: &Path) -> Option<PathBuf> {
    let real = chosen_folder().is_none() && data_folder().is_ok_and(|real| real == data);
    cfg!(target_os = "macos").then(|| {
        if real {
            SHARED.into()
        } else {
            data.join("bin")
        }
    })
}

/// The one that is running. Started through the link, its path would otherwise be that of the link.
pub fn program() -> Result<PathBuf, Error> {
    Ok(fs::canonicalize(env::current_exe()?)?)
}

pub fn read(folder: &Path, program: &Path) -> Result<Link, Error> {
    if program.iter().any(|name| name == "AppTranslocation") {
        return Ok(Link::Unmoved);
    }
    let path = folder.join(NAME);
    Ok(match fs::read_link(&path) {
        Ok(to) if fs::canonicalize(&path).is_ok_and(|real| real == program) => Link::Here(to),
        Ok(to) if is_nesso(&to) => Link::Elsewhere(to),
        Ok(to) => Link::Foreign(Some(to)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Link::Missing,
        // It isn't a link.
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => Link::Foreign(None),
        Err(error) => return Err(error.into()),
    })
}

/// Whether this is the program of a Nesso app, which can be gone.
fn is_nesso(program: &Path) -> bool {
    // Where Rune installs it on Linux.
    if program.ends_with(".local/lib/nesso-next/bin/nesso-next") {
        return true;
    }
    let app = program.ancestors().nth(3).and_then(Path::file_name);
    let app = app.unwrap_or_default().to_string_lossy();
    program.ends_with("Contents/MacOS/nesso") && app.starts_with("Nesso") && app.ends_with(".app")
}

/// Makes the link to this program, or takes it away. If the folder needs it, macOS asks for the
/// password of an administrator, and nothing changes if the person gives up. What isn't a link to
/// Nesso stays as it is, and [`read`] says what it is.
pub fn change(folder: &Path, program: &Path, install: bool) -> Result<(), Error> {
    let seen = match read(folder, program)? {
        Link::Missing => PathBuf::new(),
        Link::Here(to) | Link::Elsewhere(to) => to,
        Link::Foreign(_) | Link::Unmoved => return Ok(()),
    };
    let path = folder.join(NAME);
    let next = if install { program } else { Path::new("") };
    let args: [&OsStr; 5] = [
        CHANGE.as_ref(),
        NAME.as_ref(),
        path.as_ref(),
        seen.as_ref(),
        next.as_ref(),
    ];
    let mut done = Command::new("/bin/sh").arg("-c").args(args).output()?;
    // Only there, so that no other folder can ever ask for a password.
    if !done.status.success() && folder == Path::new(SHARED) {
        let mut ask = Command::new("/usr/bin/osascript");
        done = ask.args(["-e", AS_ADMINISTRATOR]).args(args).output()?;
    }
    let why = String::from_utf8_lossy(&done.stderr);
    let why = why.trim();
    // The number is the same in every language.
    let gave_up = why.ends_with("(-128)");
    if done.status.success() || gave_up {
        return Ok(());
    }
    Err(io::Error::other(why).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trial_never_goes_in_the_folder_of_the_system() {
        let data = Path::new("trial").join("data");
        let expected = cfg!(target_os = "macos").then(|| data.join("bin"));
        assert_eq!(folder(&data), expected);
    }
}

#[cfg(test)]
#[cfg(unix)]
mod unix_tests {
    use super::*;
    use crate::storage::tests::Folder;
    use std::os::unix::fs::{PermissionsExt, symlink};

    /// A folder for the link that isn't there yet, and a program that can be run.
    fn new() -> (Folder, PathBuf, PathBuf) {
        let folder = Folder::new();
        let root = fs::canonicalize(&folder.0).unwrap();
        let program = root.join("it's $(here) \"now\"/nesso");
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, "").unwrap();
        (folder, root.join("bin"), program)
    }

    #[test]
    fn the_link_comes_and_goes() {
        let (_folder, bin, program) = new();
        assert_eq!(read(&bin, &program), Ok(Link::Missing));
        change(&bin, &program, false).unwrap();
        assert!(!bin.exists());
        for _ in 0..2 {
            change(&bin, &program, true).unwrap();
            assert_eq!(read(&bin, &program), Ok(Link::Here(program.clone())));
        }
        change(&bin, &program, false).unwrap();
        assert_eq!(read(&bin, &program), Ok(Link::Missing));
        assert!(program.exists());
    }

    #[test]
    fn an_app_that_was_never_moved_gets_none() {
        let (_folder, bin, _) = new();
        let program = Path::new(
            "/private/var/folders/a/b/T/AppTranslocation/1/d/Nesso Next.app/Contents/MacOS/nesso",
        );
        change(&bin, program, true).unwrap();
        assert_eq!(read(&bin, program), Ok(Link::Unmoved));
        assert!(!bin.join(NAME).is_symlink());
    }

    #[test]
    fn one_to_an_app_that_is_gone_is_corrected() {
        let (_folder, bin, program) = new();
        fs::create_dir_all(&bin).unwrap();
        for gone in [
            "/none/Nesso Next.app/Contents/MacOS/nesso",
            "/none/.local/lib/nesso-next/bin/nesso-next",
        ] {
            symlink(gone, bin.join(NAME)).unwrap();
            assert_eq!(read(&bin, &program), Ok(Link::Elsewhere(gone.into())));
            change(&bin, &program, true).unwrap();
            assert_eq!(read(&bin, &program), Ok(Link::Here(program.clone())));
            change(&bin, &program, false).unwrap();
        }
    }

    #[test]
    fn what_is_not_of_nesso_stays() {
        let (_folder, bin, program) = new();
        let path = bin.join(NAME);
        fs::create_dir_all(&path).unwrap();
        let stays = |link: Link| {
            for install in [true, false] {
                assert_eq!(read(&bin, &program), Ok(link.clone()));
                change(&bin, &program, install).unwrap();
            }
            assert_eq!(read(&bin, &program), Ok(link));
        };
        stays(Link::Foreign(None));
        fs::remove_dir(&path).unwrap();
        fs::write(&path, "mine").unwrap();
        stays(Link::Foreign(None));
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
        for other in [
            "/none/nesso",
            "/none/nesso-next/bin/nesso",
            "/none/Other.app/Contents/MacOS/nesso",
            "/none/Nesso.app/Contents/MacOS/other",
        ] {
            fs::remove_file(&path).unwrap();
            symlink(other, &path).unwrap();
            stays(Link::Foreign(Some(other.into())));
        }
    }

    /// As when it changes while the person writes the password.
    #[test]
    fn what_came_after_looking_stays() {
        let (_folder, bin, program) = new();
        let path = bin.join(NAME);
        fs::create_dir_all(&bin).unwrap();
        let run = |seen: &str| {
            let mut sh = Command::new("/bin/sh");
            let sh = sh.args(["-c", CHANGE, NAME]).arg(&path);
            assert!(sh.arg(seen).arg(&program).status().unwrap().success());
        };
        fs::write(&path, "mine").unwrap();
        run("");
        run("/none/seen");
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
        fs::remove_file(&path).unwrap();
        symlink("/none/mine", &path).unwrap();
        run("");
        run("/none/seen");
        assert_eq!(fs::read_link(&path).unwrap(), Path::new("/none/mine"));
    }

    #[test]
    fn a_folder_that_cannot_be_written_says_why() {
        let (_folder, bin, program) = new();
        fs::create_dir_all(&bin).unwrap();
        let mode = |mode| fs::set_permissions(&bin, fs::Permissions::from_mode(mode)).unwrap();
        mode(0o555);
        let error = change(&bin, &program, true).unwrap_err();
        mode(0o755);
        assert!(error.message.contains("Permission denied"), "{error}");
        assert_eq!(read(&bin, &program), Ok(Link::Missing));
    }
}
