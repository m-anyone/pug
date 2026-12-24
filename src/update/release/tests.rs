use super::*;
use crate::update::{Incompatible, InvalidSources};

fn release(notes: &str) -> Release {
    Release {
        draft: false,
        prerelease: false,
        tag_name: "1.10.0".into(),
        body: Some(notes.into()),
        published_at: String::new(),
        assets: vec![],
    }
}

#[test]
fn checks_only_numeric_tags_in_semantic_version_order() {
    for tag in [
        "v1.0.0",
        "1.02.0",
        "1.2",
        "1.2.0-rc",
        "1.2.3+build",
        "../1.0.0",
    ] {
        assert!(stable(tag).is_err());
        assert!(endpoint("0.1.0", Some(tag)).is_err());
    }
    assert!(
        release("<!-- pug-upgrade-from:1.9.9 -->")
            .into_update("1.9.9", None)
            .unwrap()
            .available
    );
    for current in ["1.10.0", "2.0.0"] {
        let same_or_older = release("Legacy notes").into_update(current, None).unwrap();
        assert!(!same_or_older.available);
        assert_eq!(same_or_older.notes, "Legacy notes");
    }
}

#[test]
fn restore_checks_the_local_binary_against_the_targets_previous_thirty_releases() {
    let sources = (1..=30)
        .rev()
        .map(|i| format!("0.9.{}", i * 2))
        .collect::<Vec<_>>()
        .join(",");
    let body = format!("<!-- pug-upgrade-from:{sources} -->\nChanges");
    for current in ["0.9.60", "0.9.2"] {
        let update = release(&body).into_update(current, None).unwrap();
        assert!(update.available);
        assert_eq!(update.sources, sources);
        assert_eq!(update.notes, "Changes");
    }
    // Version 0.9.0 is 31st, and 0.9.59 was never released.
    for current in ["0.9.0", "0.9.59"] {
        let error = release(&body).into_update(current, None).unwrap_err();
        let conflict = error.downcast_ref::<Incompatible>().unwrap();
        assert_eq!(conflict.current.to_string(), current);
        assert_eq!(conflict.target.to_string(), "1.10.0");
        assert!(error.to_string().contains("sudo pug update <version>"));
    }

    let oversized = format!("<!-- pug-upgrade-from:{sources},0.9.0 -->");
    assert!(
        release(&oversized)
            .into_update("0.9.60", None)
            .unwrap_err()
            .is::<InvalidSources>()
    );
}

#[test]
fn rejects_missing_ambiguous_and_malformed_lists_even_after_a_match() {
    let valid = "<!-- pug-upgrade-from:1.0.1 -->";
    for notes in [
        "",
        "1.0.1",
        "<!-- pug-upgrade-from:1.0.1",
        &format!("text\n{valid}"),
        &format!("{valid}\n{valid}"),
    ] {
        assert!(
            release(notes)
                .into_update("1.0.1", None)
                .unwrap_err()
                .is::<InvalidSources>(),
            "{notes}"
        );
    }
    for sources in [
        "",
        "1.0.1,",
        "1.0.1,1.0.1",
        "1.0.1,1.0.2",
        "1.10.0,1.0.1",
        "2.0.0,1.0.1",
        "1.0.1,1.0.00",
        "1.0.1,beta",
        "1.0.1,1.0.0-rc",
        "1.0.1, 1.0.0",
    ] {
        let notes = format!("<!-- pug-upgrade-from:{sources} -->");
        assert!(
            release(&notes)
                .into_update("1.0.1", None)
                .unwrap_err()
                .is::<InvalidSources>(),
            "{sources}"
        );
    }
}

#[test]
fn intermediate_steps_require_the_exact_published_compatible_release() {
    let requested = Some("1.10.0");
    let notes = "<!-- pug-upgrade-from:1.9.0 -->";
    assert_eq!(
        endpoint("1.9.0", requested).unwrap(),
        "https://api.github.com/repos/mebtte/pug/releases/tags/1.10.0"
    );
    assert!(
        endpoint("1.9.0", None)
            .unwrap()
            .ends_with("/releases/latest")
    );
    for current in ["1.10.0", "2.0.0"] {
        assert!(endpoint(current, requested).is_err());
    }
    assert!(
        release(notes)
            .into_update("1.9.0", requested)
            .unwrap()
            .available
    );
    assert!(release(notes).into_update("1.9.0", Some("1.9.1")).is_err());
    assert!(
        release(notes)
            .into_update("1.8.0", requested)
            .unwrap_err()
            .is::<Incompatible>()
    );
    for (draft, prerelease) in [(true, false), (false, true)] {
        let candidate = Release {
            draft,
            prerelease,
            ..release(notes)
        };
        assert!(candidate.into_update("1.9.0", requested).is_err());
    }
}
