use super::*;
use aimes_plugin_mirror_client::BootstrapIconEntry;

const INDEX: &[u8] = br#"{"plugins":[]}"#;
const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>"#;

fn test_base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[test]
fn only_public_official_repository_urls_are_mirrored() {
    assert_eq!(
        official_rel_path(super::super::ERIKA_INDEX).as_deref(),
        Some("plugins.json")
    );
    assert!(eligible(super::super::ERIKA_INDEX));
    assert!(is_official_index(super::super::ERIKA_INDEX));

    // Official mirrors and raw URLs are recognized and mapped to repo-relative paths.
    assert_eq!(
        official_rel_path(
            "https://raw.githubusercontent.com/AimesSoft/erika_plugins/main/dist/foo.epk"
        )
        .as_deref(),
        Some("dist/foo.epk")
    );
    assert_eq!(
        official_rel_path("https://plugins.aimes-soft.com/erika/dist/foo.epk").as_deref(),
        Some("dist/foo.epk")
    );
    assert_eq!(
        official_rel_path("http://43.142.85.190/plugins/erika/dist/foo.epk").as_deref(),
        Some("dist/foo.epk")
    );
    assert_eq!(
        official_rel_path(
            "https://cdn.jsdelivr.net/gh/AimesSoft/erika_plugins@main/plugins/foo/icon.png"
        )
        .as_deref(),
        Some("plugins/foo/icon.png")
    );
    assert!(is_official_index(
        "https://plugins.aimes-soft.com/erika/v1/bootstrap.json"
    ));

    for url in [
        "https://raw.githubusercontent.com/AimesSoft/Nipaplay-plugins/refs/heads/main/plugins.json",
        "http://raw.githubusercontent.com/AimesSoft/erika_plugins/main/a",
        "https://raw.githubusercontent.com.evil/AimesSoft/erika_plugins/main/a",
        "https://user:secret@raw.githubusercontent.com/AimesSoft/erika_plugins/main/a",
        "https://raw.githubusercontent.com:443/AimesSoft/erika_plugins/main/a",
        "https://raw.githubusercontent.com/AimesSoft/erika_plugins_extra/main/a",
        "https://raw.githubusercontent.com/Other/erika_plugins/main/a",
        "https://raw.githubusercontent.com/AimesSoft/erika_plugins/main/../a",
        "https://raw.githubusercontent.com/AimesSoft/erika_plugins/main/%2e%2e/a",
        "https://raw.githubusercontent.com/AimesSoft/erika_plugins/main//a",
        "https://raw.githubusercontent.com/AimesSoft/erika_plugins/main/a?token=secret",
        "https://raw.githubusercontent.com/AimesSoft/erika_plugins/main/a#fragment",
        "https://gh-proxy.com/https://raw.githubusercontent.com/AimesSoft/erika_plugins/main/a",
        "https://bgm.tv/login",
        "file:///tmp/plugins.json",
        "/tmp/plugins.json",
    ] {
        assert!(!eligible(url), "{url}");
        assert!(official_rel_path(url).is_none(), "{url}");
    }
}

#[test]
fn official_mirror_priority_and_http_gating() {
    aimes_plugin_mirror_client::set_preferred_origin("erika", None);
    let spec = mirror_spec();
    let origins = desktop_origins();
    assert!(origins.len() >= 5);
    assert_eq!(origins[0].base_url, "http://43.142.85.190/plugins/erika/");
    assert!(origins[0].supports_bootstrap);
    assert_eq!(origins[1].base_url, "https://plugins.aimes-soft.com/erika/");
    assert!(origins[1].supports_bootstrap);
    assert_eq!(
        origins[2].base_url,
        "https://cdn.jsdelivr.net/gh/AimesSoft/erika_plugins@main/"
    );
    assert_eq!(
        origins[3].base_url,
        "https://raw.githubusercontent.com/AimesSoft/erika_plugins/main/"
    );

    // Without SHA-256 (`allow_http = false`), plaintext CN HTTP is strictly excluded.
    let https_only = spec.asset_candidates_for_origins(&origins, "dist/demo.epk", false);
    assert!(!https_only.is_empty());
    assert!(https_only.iter().all(|u| u.starts_with("https://")));
    assert_eq!(
        https_only[0],
        "https://plugins.aimes-soft.com/erika/dist/demo.epk"
    );

    // With verified SHA-256 (`allow_http = true`), CN HTTP mirror is tried first.
    let with_http = spec.asset_candidates_for_origins(&origins, "dist/demo.epk", true);
    assert_eq!(
        with_http[0],
        "http://43.142.85.190/plugins/erika/dist/demo.epk"
    );
}

#[test]
fn validates_each_resource_without_executing_scripts() {
    assert!(validate(Resource::Index, INDEX).is_ok());
    assert!(validate(Resource::Index, b"{}").is_err());
    assert!(
        validate(
            Resource::Pack,
            br#"{"id":"test.pack","name":"Test","version":"1","category":"tools","main":"main.js"}"#
        )
        .is_ok()
    );
    assert!(validate(Resource::Pack, b"{}").is_err());
    assert!(validate(Resource::Script, b"const a = 1;").is_ok());
    assert!(validate(Resource::Script, b" \n").is_err());
    assert!(validate(Resource::Script, &[0xff]).is_err());
    assert!(validate(Resource::Readme, b"# Readme\n<div>Inline HTML</div>").is_ok());
    for kind in [Resource::Script, Resource::Readme] {
        assert!(
            validate(
                kind,
                "\u{feff} \n<!DOCTYPE HTML><html>proxy error</html>".as_bytes()
            )
            .is_err()
        );
    }
    assert_eq!(image_format(SVG).unwrap(), "svg");
    assert!(image_format(b"<html>not a picture</html>").is_err());
    assert!(image_format(b"\x89PNG\r\n\x1a\ntruncated").is_err());
}

#[test]
fn package_not_found_classification_never_masks_integrity_errors() {
    assert!(is_package_not_found_error(
        "failed to download asset 'dist/a.epk' from all origins: https://example/a.epk: unexpected HTTP status 404"
    ));
    assert!(!is_package_not_found_error(
        "failed to download asset 'dist/a.epk' from all origins: http://43.142.85.190/plugins/erika/dist/a.epk: SHA-256 mismatch: expected aaa, got bbb; https://plugins.aimes-soft.com/erika/dist/a.epk: unexpected HTTP status 404"
    ));
    assert!(!is_package_not_found_error(
        "failed to download asset 'dist/a.epk' from all origins: https://example/a.epk: rejected HTML body for non-HTML asset"
    ));
    assert!(!is_package_not_found_error(
        "failed to download asset 'dist/a.epk' from all origins: https://example/a.epk: response body exceeds maximum size 33554432 bytes"
    ));
    assert!(!is_package_not_found_error(
        "failed to download asset 'dist/a.epk' from all origins: https://example/a.epk: HTTP request failed: timeout"
    ));
}

#[test]
fn cache_validates_reuses_recovers_and_repairs_images() {
    let root = std::env::temp_dir().join(format!("erika-market-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let address = "https://raw.githubusercontent.com/AimesSoft/erika_plugins/main/icon.svg";
    let first = cache_image_with(&root, address, |_| Ok(SVG.to_vec())).unwrap();
    assert_eq!(first.extension().unwrap(), "svg");
    assert_eq!(
        cache_image_with(&root, address, |_| Ok(SVG.to_vec())).unwrap(),
        first
    );
    assert_eq!(
        cache_image_with(&root, address, |_| Err("offline".into())).unwrap(),
        first
    );
    std::fs::write(&first, b"damaged").unwrap();
    assert!(cache_image_with(&root, address, |_| Err("offline".into())).is_none());
    assert_eq!(
        cache_image_with(&root, address, |_| Ok(SVG.to_vec())).unwrap(),
        first
    );
    assert_eq!(std::fs::read(&first).unwrap(), SVG);
    assert!(cache_image_with(&root, "bad", |_| Ok(b"<html>error</html>".to_vec())).is_none());
    assert!(!std::fs::read_dir(&root).unwrap().any(|entry| {
        entry
            .unwrap()
            .path()
            .extension()
            .is_some_and(|ext| ext == "tmp")
    }));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn inline_icon_decode_and_trusted_hash_cache_hit() {
    let root =
        std::env::temp_dir().join(format!("erika-inline-icon-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let mut raw_icons = BTreeMap::new();
    raw_icons.insert(
        "erika.demo".to_string(),
        BootstrapIconEntry {
            path: "plugins/erika.demo/icon.svg".to_string(),
            mime: "image/svg+xml".to_string(),
            base64: test_base64_encode(SVG),
        },
    );
    let decoded = decode_inline_icons(&raw_icons, IMAGE_LIMIT as usize);
    let icon = decoded.get("erika.demo").expect("decoded inline icon");
    assert_eq!(icon.path, "plugins/erika.demo/icon.svg");
    assert_eq!(icon.bytes, SVG);

    let address = "https://raw.githubusercontent.com/AimesSoft/erika_plugins/refs/heads/main/plugins/erika.demo/icon.svg";
    let cached = write_validated_image_cache(&root, address, &icon.bytes).unwrap();
    assert!(cached.is_file());

    let expected_sha = sha256_hex(SVG);
    assert_eq!(
        find_cached_image_by_hash(&root, address, &expected_sha),
        Some(cached.clone())
    );
    assert_eq!(
        find_cached_image_by_hash(&root, address, &"0".repeat(64)),
        None
    );

    // Corrupting the cached file invalidates the hash-verified hit.
    std::fs::write(&cached, b"corrupted").unwrap();
    assert_eq!(find_cached_image_by_hash(&root, address, &expected_sha), None);

    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn concurrent_cache_writers_publish_complete_images() {
    let root = std::env::temp_dir().join(format!("erika-market-parallel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let paths: Vec<_> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..8)
            .map(|_| {
                let root = &root;
                scope.spawn(move || {
                    cache_image_with(root, "same-icon", |_| Ok(SVG.to_vec())).unwrap()
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect()
    });
    assert!(paths.iter().all(|path| path == &paths[0]));
    assert_eq!(std::fs::read(&paths[0]).unwrap(), SVG);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    std::fs::remove_dir_all(root).unwrap();
}

/// Opt-in network verification: only public resources, no plugin runtime.
#[test]
#[ignore]
fn live_market_mirror_resources_and_isolated_install() {
    let root = super::super::folder().expect("isolated plugin directory");
    assert!(
        root.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("erika-market-verify-")
    );
    std::fs::create_dir_all(&root).unwrap();
    let listings = super::super::read_index(super::super::ERIKA_INDEX).unwrap();
    assert!(!listings.is_empty());
    let listing = listings
        .iter()
        .find(|listing| matches!(listing.files, super::super::Files::Folder(_)))
        .unwrap();
    let pack = super::super::install(listing).unwrap();
    let folder = root.join(&pack.id);
    assert!(folder.join("pack.json").is_file());
    if !pack.main.is_empty() {
        assert!(folder.join(&pack.main).is_file());
    }
    if let Some(image) = pack.image {
        image_format(&std::fs::read(folder.join(image)).unwrap()).unwrap();
    }
    println!(
        "isolated install: {}, package={:?}, script downloaded but never executed",
        pack.id, listing.package
    );
}

#[test]
fn relative_addresses_keep_the_original_repository_base() {
    let base = super::super::ERIKA_INDEX;
    assert_eq!(
        super::super::beside(base, "tools/icon.png"),
        "https://raw.githubusercontent.com/AimesSoft/erika_plugins/refs/heads/main/tools/icon.png"
    );
    assert_eq!(
        super::super::beside(base, "dist/demo.epk"),
        "https://raw.githubusercontent.com/AimesSoft/erika_plugins/refs/heads/main/dist/demo.epk"
    );
}
