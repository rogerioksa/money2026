use super::*;

#[test]
fn pbkdf2_matches_rfc_6070_vector() {
    let dk = pbkdf2_sha256(b"password", b"salt", 1, 32);
    assert_eq!(
        hex_encode(&dk),
        "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
    );
    let dk = pbkdf2_sha256(b"password", b"salt", 2, 32);
    assert_eq!(
        hex_encode(&dk),
        "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"
    );
}

#[test]
fn local_password_setup_login_and_change() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(&dir.path().join("db.sqlite3")).unwrap();

    assert!(!db.has_password().unwrap());
    assert!(!db.auth_status(false).unwrap().authenticated);
    assert!(db.auth_login("senha".into()).is_err());

    let status = db.auth_setup("senha123".into()).unwrap();
    assert!(status.has_password);
    assert!(status.authenticated);
    assert_eq!(status.active_profile_id, Some(1));
    assert!(db.auth_setup("outra".into()).is_err());
    assert!(!db.auth_status(false).unwrap().authenticated);
    assert!(db.auth_login("errada".into()).is_err());
    assert!(db.auth_login("senha123".into()).unwrap().authenticated);
    assert!(db
        .auth_change_password("errada".into(), "novasenha".into())
        .is_err());
    assert!(
        db.auth_change_password("senha123".into(), "novasenha".into())
            .unwrap()
            .authenticated
    );
    assert!(db.auth_login("senha123".into()).is_err());
    assert!(db.auth_login("novasenha".into()).unwrap().authenticated);
}

#[test]
fn profile_names_kinds_and_single_active_constraint() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(&dir.path().join("db.sqlite3")).unwrap();

    assert!(db
        .create_profile(ProfileInput {
            name: "Pessoal".into(),
            kind: "business".into(),
        })
        .is_err());
    assert!(db
        .create_profile(ProfileInput {
            name: "Empresa".into(),
            kind: "invalid".into(),
        })
        .is_err());

    let business = db
        .create_profile(ProfileInput {
            name: "Empresa".into(),
            kind: "business".into(),
        })
        .unwrap();
    assert!(!business.active);
    assert_eq!(db.list_profiles().unwrap().len(), 2);

    let active = db.set_active_profile(business.id).unwrap();
    assert!(active.active);
    assert_eq!(db.active_profile_id().unwrap(), business.id);
    assert_eq!(
        db.list_profiles()
            .unwrap()
            .into_iter()
            .filter(|p| p.active)
            .count(),
        1
    );

    let renamed = db
        .update_profile(
            business.id,
            ProfileInput {
                name: "Empresa LTDA".into(),
                kind: "business".into(),
            },
        )
        .unwrap();
    assert_eq!(renamed.name, "Empresa LTDA");
    assert!(db.set_active_profile(9999).is_err());
}
