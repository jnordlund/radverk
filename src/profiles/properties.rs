use super::*;
use crate::tests::{key, paint, settle};
use crossterm::event::KeyCode::{BackTab, Tab};
use proptest::{collection::vec, prelude::*, sample::select};

fn form() -> Panel {
    let mut panel = Panel::welcome(Profiles::default());
    panel.command(Command::Add).unwrap();
    panel
}

fn paste(panel: &mut Panel, field: usize, text: &str) {
    panel.command(Command::Field(field)).unwrap();
    panel.paste(Secret::new(text.into()));
}

fn option() -> impl Strategy<Value = String> {
    let names = vec![
        "Server",
        "Data Source",
        "Initial Catalog",
        "Database",
        "User ID",
        "UID",
        "Password",
        "PWD",
        "Encrypt",
        "TrustServerCertificate",
        "Integrated Security",
    ];
    (select(names), any::<bool>(), " {0,2}", "[a-z0-9.,]{1,12}").prop_map(
        |(name, lower, space, value)| {
            let name = if lower {
                name.to_lowercase()
            } else {
                name.into()
            };
            format!("{space}{name}{space}={value}")
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// #262: names keep their punctuation, connection strings stay out of sight.
    #[test]
    fn pasted_names_are_kept_and_connection_strings_are_rejected(
        field in select(vec![USER, DATABASE]),
        name in "(app|lab|å)[a-z;_ -]{0,6}=?[a-z=_ -]{0,6}",
        options in vec(option(), 1..5),
    ) {
        let mut panel = form();
        panel.form.as_mut().unwrap().fields[field].clear();
        paste(&mut panel, field, &name);
        prop_assert!(!panel.error);
        prop_assert_eq!(&panel.form.as_ref().unwrap().fields[field], &name);
        paste(&mut panel, field, &options.join(";"));
        prop_assert!(panel.error);
        prop_assert_eq!(&panel.form.as_ref().unwrap().fields[field], &name);
    }

    /// #265: each sign-in method gets its own draft back, and never the password.
    #[test]
    fn switching_authentication_never_mixes_drafts(
        steps in vec((select(vec![-1isize, 1]), "[a-z@.]{0,4}"), 1..16),
        keyring in any::<bool>(),
    ) {
        let mut panel = form();
        if keyring {
            panel.command(Command::Cycle(STORAGE, 1)).unwrap();
        }
        let storage = panel.form.as_ref().unwrap().fields[STORAGE].clone();
        let (mut sql, mut entra) = (String::new(), String::new());
        for (delta, typed) in steps {
            let form = panel.form.as_ref().unwrap();
            if !form.kerberos() {
                let draft = if form.entra() { &mut entra } else { &mut sql };
                draft.push_str(&typed);
                paste(&mut panel, USER, &typed);
            }
            if panel.form.as_ref().unwrap().order().contains(&PASSWORD) {
                paste(&mut panel, PASSWORD, "synthetic");
            }
            panel.command(Command::Cycle(AUTH, delta)).unwrap();
            let form = panel.form.as_ref().unwrap();
            prop_assert!(form.secret.is_empty());
            if !form.kerberos() {
                prop_assert_eq!(&form.fields[USER], if form.entra() { &entra } else { &sql });
            }
            if !form.entra() && !form.kerberos() {
                prop_assert_eq!(&form.fields[STORAGE], &storage);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// #263: looking at another field does not change what was tested.
    #[test]
    fn a_failed_test_stays_visible_until_a_value_changes(
        moves in vec(select(vec![Some(Tab), Some(BackTab), None]), 1..12),
        fields in vec(select(vec![USER, PASSWORD, DATABASE, HOST]), 12),
    ) {
        let mut app = App::new();
        let mut panel = form();
        panel.job = Some(start(|| {
            Ok(Update::TestFailed(Failure {
                reason: "Login rejected.".into(),
                field: Some(TestField::Password),
                stage: "Login",
                code: "18456".into(),
            }))
        }));
        app.dialog = Some(Dialog::Profiles(Box::new(panel)));
        settle(&mut app);
        for (step, field) in moves.into_iter().zip(fields) {
            match step {
                Some(code) => key(&mut app, code),
                None => app.act(ProfileCommand(Command::Field(field))),
            }
            let screen = paint(&mut app, 80, 24);
            prop_assert!(screen.contains("Test failed · Stage  Login  "), "{}", screen);
        }
        app.act(ProfileCommand(Command::Field(DATABASE)));
        key(&mut app, crossterm::event::KeyCode::Char('x'));
        prop_assert!(!paint(&mut app, 80, 24).contains("Test failed"));
    }
}
