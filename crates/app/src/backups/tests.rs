use super::*;

fn after(phase: &mut Phase, event: Event) -> Vec<Effect> {
    step(phase, event).into_iter().collect()
}

fn done(result: Result<Option<String>, Error>) -> Event {
    let shown = Shown {
        folder: Ok("/copies".into()),
        copies: Ok(Vec::new()),
    };
    Event::Done(shown, result)
}

#[test]
fn one_thing_at_a_time() {
    let mut phase = Phase::Idle;
    let asked = after(&mut phase, Event::Press(Wanted::Copy));
    assert!(matches!(asked[..], [Effect::Ask(Wanted::Copy)]));
    assert!(after(&mut phase, Event::Press(Wanted::Folder)).is_empty());
    // A page opened again under the dialog doesn't lose what the person is choosing.
    assert!(after(&mut phase, Event::Open).is_empty());
    let work = after(&mut phase, Event::Chosen(Ok(Some("/a.db".into()))));
    assert!(matches!(&work[..], [Effect::Work(Some((Wanted::Copy, _)))]));
    assert!(after(&mut phase, Event::Press(Wanted::Folder)).is_empty());

    let shown = after(&mut phase, done(Ok(Some("Saved".into()))));
    assert!(matches!(shown[..], [Effect::Show(_), Effect::Say(_)]));
    assert!(matches!(phase, Phase::Idle));
}

#[test]
fn a_choice_that_fails_or_is_given_up_leaves_the_page_ready() {
    let mut phase = Phase::Choosing(Wanted::Folder);
    assert!(after(&mut phase, Event::Chosen(Ok(None))).is_empty());
    assert!(matches!(phase, Phase::Idle));

    let mut phase = Phase::Choosing(Wanted::Folder);
    let why = after(&mut phase, Event::Chosen(Err("no portal".into())));
    assert!(matches!(&why[..], [Effect::Refuse(why)] if why.contains("no portal")));
    assert!(matches!(phase, Phase::Idle));

    let mut phase = Phase::Working;
    let full = std::io::Error::other("the disk is full").into();
    let why = after(&mut phase, done(Err(full)));
    assert!(matches!(&why[..], [Effect::Show(_), Effect::Refuse(why)] if why.contains("full")));
    assert!(matches!(phase, Phase::Idle));
}

#[test]
fn the_home_is_written_short() {
    let folder = env::home_dir().unwrap().join("Documents");
    let short = format!("~{MAIN_SEPARATOR}Documents");
    assert_eq!(in_home(&folder), short);
    let missing = Error {
        code: nesso_host::ErrorCode::NoPluginFolder,
        message: String::new(),
        reason: Some(display_path(&folder).into_owned()),
    };
    assert!(explain(&missing, About::Document).contains(&short));
    assert_eq!(
        in_home(Path::new("/Volumes/Archive")),
        format!("{MAIN_SEPARATOR}Volumes{MAIN_SEPARATOR}Archive")
    );
}

#[cfg(windows)]
#[test]
fn windows_paths_are_written_without_the_verbatim_prefix() {
    assert_eq!(
        display_path(Path::new(r"\\?\C:\Documents\Library")),
        r"C:\Documents\Library"
    );
    assert_eq!(
        display_path(Path::new(r"\\?\UNC\server\share\Library")),
        r"\\server\share\Library"
    );
    assert_eq!(
        display_path(Path::new("C:/Documents/Library")),
        r"C:\Documents\Library"
    );
}
