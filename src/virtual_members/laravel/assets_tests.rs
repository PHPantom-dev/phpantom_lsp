use super::*;
use crate::test_fixtures::write_file_at;

fn world(root: &Path) -> AssetWorld {
    let public = root.join("public");
    AssetWorld {
        root: Some(root.to_path_buf()),
        has_public: public.is_dir(),
        mix: (!public.join("hot").exists())
            .then(|| MixManifest::read(root))
            .flatten(),
        has_vite: has_vite_config(root),
        inertia: None,
    }
}

#[test]
fn an_asset_is_judged_against_public() {
    let dir = tempfile::tempdir().unwrap();
    write_file_at(dir.path(), "public/css/app.css", "");
    let world = world(dir.path());

    assert_eq!(world.judge(StringKeyKind::Asset, "css/app.css"), Some(true));
    assert_eq!(
        world.judge(StringKeyKind::Asset, "css/app.css?v=3"),
        Some(true),
        "a cache-busting query string is not part of the path"
    );
    assert_eq!(
        world.judge(StringKeyKind::Asset, "css"),
        Some(true),
        "a directory is a valid prefix to link under"
    );
    assert_eq!(world.judge(StringKeyKind::Asset, "css/ap.css"), Some(false));
    assert_eq!(
        world.judge(StringKeyKind::Asset, "storage/avatars/1.png"),
        None,
        "uploads behind `storage:link` only exist at runtime"
    );
    assert_eq!(
        world.judge(StringKeyKind::Asset, "https://cdn.example.com/app.css"),
        None
    );
}

#[test]
fn an_asset_is_not_judged_without_public() {
    let dir = tempfile::tempdir().unwrap();
    let world = world(dir.path());
    assert_eq!(world.judge(StringKeyKind::Asset, "css/app.css"), None);
}

#[test]
fn a_mix_key_is_judged_against_the_manifest() {
    let dir = tempfile::tempdir().unwrap();
    write_file_at(
        dir.path(),
        "public/mix-manifest.json",
        r#"{"\/js\/app.js": "\/js\/app.js?id=abc"}"#,
    );
    let world = world(dir.path());
    assert_eq!(
        world.judge(StringKeyKind::MixAsset, "js/app.js"),
        Some(true)
    );
    assert_eq!(
        world.judge(StringKeyKind::MixAsset, "/js/app.js"),
        Some(true)
    );
    assert_eq!(
        world.judge(StringKeyKind::MixAsset, "js/ap.js"),
        Some(false)
    );

    write_file_at(dir.path(), "public/hot", "http://localhost:8080");
    let world = self::world(dir.path());
    assert_eq!(
        world.judge(StringKeyKind::MixAsset, "js/ap.js"),
        None,
        "the dev server answers without the manifest"
    );
}

#[test]
fn a_vite_entry_is_judged_only_in_a_vite_project() {
    let dir = tempfile::tempdir().unwrap();
    write_file_at(dir.path(), "resources/js/app.js", "");
    let world_without = world(dir.path());
    assert_eq!(
        world_without.judge(StringKeyKind::ViteAsset, "resources/js/missing.js"),
        None
    );

    write_file_at(dir.path(), "vite.config.js", "export default {}");
    let world = world(dir.path());
    assert_eq!(
        world.judge(StringKeyKind::ViteAsset, "resources/js/app.js"),
        Some(true)
    );
    assert_eq!(
        world.judge(StringKeyKind::ViteAsset, "resources/js/missing.js"),
        Some(false)
    );
}
