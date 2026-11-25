//! Anchored canvases (schema 19, SPEC §8): writing both halves of an anchor, and the `anchors`
//! check that reports when the two halves disagree.

use dunnenote_format::{
    payload, settings_keys, verify, At, Error, Frame, Notebook, Settings, VerifyLevel,
};
use serde_json::{json, Value};
use tempfile::TempDir;

#[path = "support/written.rs"]
mod written;
use written::{settings, PNG};

#[path = "support/common.rs"]
mod common;
use common::{assert_clean, count, new_notebook, page_in};

const HOST: Frame = Frame {
    x: 40,
    y: 60,
    width: 400,
    height: 300,
};

/// A paragraph holding some text, then the anchors, then more text.
fn doc_with(anchors: &[&str]) -> Value {
    let mut inline = vec![payload::text("Before ", vec![])];
    inline.extend(
        anchors
            .iter()
            .map(|id| payload::canvas_anchor(id, "around")),
    );
    inline.push(payload::text(" after.", vec![]));
    payload::doc(vec![payload::paragraph(inline)])
}

/// The detail of every `anchors` finding.
fn anchor_findings(nb: &Notebook) -> Vec<String> {
    let reopened = Notebook::open(nb.root()).unwrap();
    verify(&reopened, VerifyLevel::Full)
        .unwrap()
        .findings
        .into_iter()
        .filter(|f| f.check == "anchors")
        .map(|f| f.detail)
        .collect()
}

#[test]
fn an_anchored_picture_is_written_as_dunnenote_writes_one() {
    let dir = TempDir::new().unwrap();
    let (mut nb, root) = new_notebook(&dir, "Anchored");
    let page = page_in(&mut nb, &root);
    let (host, pic) = nb
        .write(|w| {
            let host = w.add_rich_text(&page, HOST, None, &Settings::new())?;
            let pic =
                w.add_anchored_picture(&host, None, PNG, &settings(json!({"alt": "A diagram"})))?;
            w.set_rich_text(&host, &doc_with(&[&pic]))?;
            Ok((host, pic))
        })
        .unwrap();

    let c = nb.canvas(&pic).unwrap();
    assert_eq!(c.page_id, page);
    // Stored at the host's right edge + 16, level with its top (DunneNote's "Picture in text").
    assert_eq!((c.x, c.y), (40 + 400 + 16, 60));
    // The image's own size (16×16) fits the host, so it is kept.
    assert_eq!((c.width, c.height), (16, 16));
    assert_eq!(
        c.settings.get(settings_keys::ANCHORED_IN),
        Some(&Value::String(host.clone()))
    );
    assert_eq!(c.settings.get("alt"), Some(&json!("A diagram")));
    // The anchor node, attribute for attribute as DunneNote's editor stores it.
    assert_eq!(
        payload::canvas_anchor(&pic, "around"),
        json!({"type": "canvas_anchor", "attrs": {
            "canvasId": pic, "placement": "inline", "offsetX": 0, "offsetY": 0, "wrap": "around"
        }})
    );
    assert!(anchor_findings(&nb).is_empty());
    assert_clean(nb.root());
}

#[test]
fn a_picture_wider_than_its_host_is_scaled_to_fit() {
    let dir = TempDir::new().unwrap();
    let (mut nb, root) = new_notebook(&dir, "Narrow");
    let page = page_in(&mut nb, &root);
    let pic = nb
        .write(|w| {
            let host = w.add_rich_text(&page, Frame::new(0, 0, 8, 40), None, &Settings::new())?;
            let pic = w.add_anchored_picture(&host, None, PNG, &Settings::new())?;
            w.set_rich_text(&host, &doc_with(&[&pic]))?;
            Ok(pic)
        })
        .unwrap();
    let c = nb.canvas(&pic).unwrap();
    assert_eq!((c.width, c.height), (8, 8), "16×16 fitted to an 8 px host");
    // An explicit size is used as given.
    let sized = nb
        .write(|w| {
            let host = w.add_rich_text(&page, HOST, None, &Settings::new())?;
            let pic = w.add_anchored_picture(&host, Some((120, 90)), PNG, &Settings::new())?;
            w.set_rich_text(&host, &doc_with(&[&pic]))?;
            Ok(pic)
        })
        .unwrap();
    let c = nb.canvas(&sized).unwrap();
    assert_eq!((c.width, c.height), (120, 90));
    assert_clean(nb.root());
}

#[test]
fn only_a_visible_rich_text_canvas_can_host() {
    let dir = TempDir::new().unwrap();
    let (mut nb, root) = new_notebook(&dir, "Hosts");
    let page = page_in(&mut nb, &root);
    let err = nb
        .write(|w| {
            let not_text = w.add_picture(&page, (0, 0), None, PNG, &Settings::new())?;
            w.add_anchored_picture(&not_text, None, PNG, &Settings::new())
        })
        .unwrap_err();
    assert!(matches!(err, Error::Invalid(_)), "{err:?}");
    let err = nb
        .write(|w| {
            let hidden = w.add_rich_text(&page, HOST, None, &settings(json!({"hidden": true})))?;
            w.add_anchored_picture(&hidden, None, PNG, &Settings::new())
        })
        .unwrap_err();
    assert!(matches!(err, Error::Invalid(_)), "{err:?}");
    // Both writes rolled back: nothing was added.
    assert_eq!(count(nb.root(), "SELECT count(*) FROM canvas_instances"), 0);
}

#[test]
fn verify_reports_each_way_the_two_halves_can_disagree() {
    let dir = TempDir::new().unwrap();
    let (mut nb, root) = new_notebook(&dir, "Mismatches");
    let page = page_in(&mut nb, &root);
    let other_page = nb
        .write(|w| {
            let s = w.add_section(&root, "Elsewhere", At::End)?;
            w.add_page(&s, "Other", At::End)
        })
        .unwrap();
    let missing = "01920000-0000-7000-8000-0000000000ff";

    let ids = nb
        .write(|w| {
            let host = w.add_rich_text(&page, HOST, None, &Settings::new())?;
            // 1. Anchored, but the host's text never names it (an orphan).
            let orphan = w.add_anchored_picture(&host, None, PNG, &Settings::new())?;
            // 2. Named twice by the host's text.
            let twice = w.add_anchored_picture(&host, None, PNG, &Settings::new())?;
            // 3. Named by the text, but not anchored (no anchoredIn).
            let loose = w.add_picture(&page, (0, 0), None, PNG, &Settings::new())?;
            // 4. Named by the text, anchored here, but not a picture.
            let sketch = w.add_sketch(
                &page,
                Frame::new(0, 0, 50, 50),
                &[],
                &settings(json!({"anchoredIn": host})),
            )?;
            w.set_rich_text(
                &host,
                &doc_with(&[&twice, &twice, &loose, &sketch, missing]),
            )?;
            // 5. anchoredIn names a rich text canvas on another page.
            let far_host = w.add_rich_text(&other_page, HOST, None, &Settings::new())?;
            let far = w.add_picture(
                &page,
                (0, 0),
                None,
                PNG,
                &settings(json!({"anchoredIn": far_host})),
            )?;
            // 6. anchoredIn names a canvas that is not rich text.
            let not_text = w.add_picture(&page, (0, 0), None, PNG, &Settings::new())?;
            let on_picture = w.add_picture(
                &page,
                (0, 0),
                None,
                PNG,
                &settings(json!({"anchoredIn": not_text})),
            )?;
            // 7. A malformed anchoredIn reads as absent, exactly as in DunneNote: no finding.
            w.add_picture(
                &page,
                (0, 0),
                None,
                PNG,
                &settings(json!({"anchoredIn": "not-an-id"})),
            )?;
            Ok([orphan, twice, loose, sketch, far, on_picture])
        })
        .unwrap();
    let [orphan, twice, loose, sketch, far, on_picture] = &ids;

    let findings = anchor_findings(&nb);
    let has = |id: &str, words: &str| findings.iter().any(|f| f.contains(id) && f.contains(words));
    assert!(
        has(orphan, "no anchor in that text names it"),
        "{findings:#?}"
    );
    assert!(has(twice, "more than once"), "{findings:#?}");
    assert!(
        has(loose, "its anchoredIn does not name this canvas"),
        "{findings:#?}"
    );
    assert!(has(sketch, "draws only pictures"), "{findings:#?}");
    assert!(has(missing, "it does not exist"), "{findings:#?}");
    assert!(has(far, "not a visible rich text canvas"), "{findings:#?}");
    assert!(
        has(on_picture, "not a visible rich text canvas"),
        "{findings:#?}"
    );
    assert_eq!(findings.len(), 7, "{findings:#?}");
}

#[test]
fn a_hidden_host_draws_nothing() {
    let dir = TempDir::new().unwrap();
    let (mut nb, root) = new_notebook(&dir, "Hidden");
    let page = page_in(&mut nb, &root);
    let pic = nb
        .write(|w| {
            let host = w.add_rich_text(&page, HOST, None, &Settings::new())?;
            let pic = w.add_anchored_picture(&host, None, PNG, &Settings::new())?;
            w.set_rich_text(&host, &doc_with(&[&pic]))?;
            w.merge_settings(&host, &settings(json!({"hidden": true})))?;
            Ok(pic)
        })
        .unwrap();
    // One finding: the picture's host is hidden. A hidden host is not drawn, so its anchors draw
    // no placeholders and are not reported again.
    let findings = anchor_findings(&nb);
    assert_eq!(findings.len(), 1, "{findings:#?}");
    assert!(findings[0].contains(&pic) && findings[0].contains("not a visible"));
}

#[test]
fn a_blob_used_again_in_one_write_is_stored_once() {
    let dir = TempDir::new().unwrap();
    let (mut nb, root) = new_notebook(&dir, "Reuse");
    let page = page_in(&mut nb, &root);
    nb.write(|w| {
        let host = w.add_rich_text(&page, HOST, None, &Settings::new())?;
        let mut anchors = Vec::new();
        for _ in 0..50 {
            anchors.push(w.add_anchored_picture(&host, None, PNG, &Settings::new())?);
        }
        let refs: Vec<&str> = anchors.iter().map(String::as_str).collect();
        w.set_rich_text(&host, &doc_with(&refs))
    })
    .unwrap();
    assert_eq!(
        count(
            nb.root(),
            "SELECT refcount FROM blobs WHERE size_bytes = 95"
        ),
        50
    );
    assert_clean(nb.root());
}

#[test]
fn a_damaged_blob_file_is_still_caught_on_its_first_use_in_a_write() {
    let dir = TempDir::new().unwrap();
    let (mut nb, root) = new_notebook(&dir, "Damaged");
    let page = page_in(&mut nb, &root);
    let hash = nb
        .write(|w| {
            w.add_picture(&page, (0, 0), None, PNG, &Settings::new())?;
            w.put_blob(PNG)
        })
        .unwrap();
    // Replace the stored file (SPEC §6: blobs/sha256/aa/bb/<hash>.bin) with different bytes of
    // the same length.
    let file = nb
        .root()
        .join("blobs/sha256")
        .join(&hash[0..2])
        .join(&hash[2..4])
        .join(format!("{hash}.bin"));
    assert!(file.is_file(), "{}", file.display());
    let mut bytes = std::fs::read(&file).unwrap();
    bytes[40] ^= 0xFF;
    std::fs::write(&file, &bytes).unwrap();
    let err = nb
        .write(|w| {
            w.add_picture(&page, (0, 0), None, PNG, &Settings::new())?;
            w.add_picture(&page, (9, 0), None, PNG, &Settings::new())
        })
        .unwrap_err();
    assert!(matches!(err, Error::BlobCorrupt { .. }), "{err:?}");
}
