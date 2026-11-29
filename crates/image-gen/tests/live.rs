#![allow(clippy::unwrap_used)] // test helpers may unwrap
//! Starts the real engine with tier 1 and makes a picture through its API, as the extension does.
//! Needs the engine and SD-Turbo's files, so it is ignored unless asked for:
//!
//! `IMAGE_GEN_LIVE_BIN=<folder with sd-server> IMAGE_GEN_LIVE_IMAGES=<images folder with
//! models/sd-turbo/> cargo test -p image-gen --test live -- --ignored --nocapture`
//!
//! With `IMAGE_GEN_LIVE_EXTENSION=<command>` it also runs that command while the server is up
//! (with `PISTACHIO_IMAGES_DIR` set), for a harness that loads the pi extension.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use image_gen::catalog::MODELS;
use image_gen::server::{STATUS_FILE, Server};
use serde_json::{Value, json};

fn env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

#[test]
#[ignore = "needs the engine and SD-Turbo"]
fn makes_a_picture_with_previews() {
    let (Some(bin), Some(images)) = (env("IMAGE_GEN_LIVE_BIN"), env("IMAGE_GEN_LIVE_IMAGES"))
    else {
        eprintln!("set IMAGE_GEN_LIVE_BIN and IMAGE_GEN_LIVE_IMAGES");
        return;
    };
    let model = &MODELS[0];
    let started = Instant::now();
    let server =
        Server::start(&bin, model, &images.join("models").join(model.id), &images).unwrap();
    eprintln!("server up in {:?}", started.elapsed());
    let status: Value =
        serde_json::from_str(&std::fs::read_to_string(images.join(STATUS_FILE)).unwrap()).unwrap();
    let key = status["key"].as_str().unwrap().to_owned();
    let base = format!("http://127.0.0.1:{}", server.port);
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .new_agent();
    let auth = format!("Bearer {key}");

    // Without the key the server refuses.
    let refused = agent.get(format!("{base}/sdcpp/v1/models/status")).call();
    assert!(refused.is_err());

    let job: Value = agent
        .post(format!("{base}/sdcpp/v1/img_gen"))
        .header("Authorization", &auth)
        .header("Content-Type", "application/json")
        .send(
            json!({
                "prompt": "a red fox sitting in a snowy forest, photograph",
                "width": 512, "height": 512, "seed": 42, "batch_count": 1,
                "sample_params": {"sample_steps": 4, "guidance": {"txt_cfg": 1.0}},
                "preview": model.recipe.preview, "preview_interval": 1, "output_format": "png",
            })
            .to_string(),
        )
        .unwrap()
        .body_mut()
        .read_to_string()
        .map(|text| serde_json::from_str(&text).unwrap())
        .unwrap();
    let id = job["id"].as_str().unwrap().to_owned();
    let mut previews = 0;
    let mut stages = Vec::new();
    let done = loop {
        let state: Value = agent
            .get(format!("{base}/sdcpp/v1/jobs/{id}"))
            .header("Authorization", &auth)
            .call()
            .unwrap()
            .body_mut()
            .read_to_string()
            .map(|text| serde_json::from_str(&text).unwrap())
            .unwrap();
        let stage = state["progress"]["stage"].as_str().unwrap_or("").to_owned();
        if stages.last() != Some(&stage) {
            eprintln!("{:?} {stage} {}", started.elapsed(), state["progress"]);
            stages.push(stage);
        }
        if state["preview"]["b64_json"].is_string() {
            previews += 1;
        }
        match state["status"].as_str() {
            Some("completed") => break state,
            Some("failed" | "cancelled") => panic!("{state}"),
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    let png = done["result"]["images"][0]["b64_json"].as_str().unwrap();
    assert!(png.starts_with("iVBORw0KGgo"), "a PNG");
    eprintln!(
        "done in {:?}, {previews} polls with a preview, stages {stages:?}",
        started.elapsed()
    );
    assert!(previews > 0, "previews arrive while it draws");

    if let Some(command) = std::env::var_os("IMAGE_GEN_LIVE_EXTENSION") {
        let output = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(command)
            .env("PISTACHIO_IMAGES_DIR", &images)
            .output()
            .unwrap();
        eprintln!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.status.success());
    }
    drop(server);
    assert!(!images.join(STATUS_FILE).exists(), "stopping forgets it");
}
