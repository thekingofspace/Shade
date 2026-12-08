use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn tool(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_shade-sar")).args(arguments).output().expect("shade-sar runs")
}

fn text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/sar-mod")
}

fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("shade-sar-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn the_cli_builds_inspects_and_extracts_the_example_mod() {
    let root = scratch("example");
    let out = root.join("Lanterns.sar");
    let example = example();
    let built = tool(&["build", example.to_str().unwrap(), "-o", out.to_str().unwrap()]);
    assert!(built.status.success(), "{}", text(&built));
    assert!(text(&built).contains("Lanterns 1.0.0: 7 instance(s), 2 script(s), 2 asset(s), entry point Main"), "{}", text(&built));
    let info = tool(&["info", out.to_str().unwrap()]);
    assert!(info.status.success());
    let info = text(&info);
    assert!(info.contains("Lanterns") && info.contains("shade-sar") && info.contains("Entry point   Main"), "{info}");
    let list = text(&tool(&["list", out.to_str().unwrap()]));
    for path in ["tree", "Main.script.luau", "lib/Lanterns.luau", "data/lanterns.json", "ui/lantern.png", "5 file(s)"] {
        assert!(list.contains(path), "{path} missing from {list}");
    }
    let unpacked = root.join("unpacked");
    let extracted = tool(&["extract", out.to_str().unwrap(), unpacked.to_str().unwrap()]);
    assert!(extracted.status.success(), "{}", text(&extracted));
    assert_eq!(std::fs::read(unpacked.join("assets/data/lanterns.json")).unwrap(), std::fs::read(example.join("assets/data/lanterns.json")).unwrap());
    assert!(std::fs::read_to_string(unpacked.join("tree.shademodel")).unwrap().contains("\"SarFolder\""));
    let check = tool(&["check", example.to_str().unwrap()]);
    assert!(check.status.success() && text(&check).starts_with("OK Lanterns"), "{}", text(&check));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn new_makes_a_folder_that_builds_and_errors_exit_non_zero() {
    let root = scratch("new");
    let made = tool(&["new", "Starter", "--dir", root.to_str().unwrap()]);
    assert!(made.status.success(), "{}", text(&made));
    let built = tool(&["build", root.join("Starter").to_str().unwrap()]);
    assert!(built.status.success(), "{}", text(&built));
    assert!(root.join("Starter.sar").is_file());
    std::fs::write(root.join("Starter/notes.txt"), "stray").unwrap();
    let broken = tool(&["build", root.join("Starter").to_str().unwrap()]);
    assert_eq!(broken.status.code(), Some(1));
    assert!(text(&broken).contains("notes.txt: unknown file"), "{}", text(&broken));
    assert_eq!(tool(&["frobnicate"]).status.code(), Some(2));
    assert_eq!(tool(&["info", root.join("missing.sar").to_str().unwrap()]).status.code(), Some(1));
    assert!(text(&tool(&["--version"])).starts_with("shade-sar "));
    let _ = std::fs::remove_dir_all(&root);
}
