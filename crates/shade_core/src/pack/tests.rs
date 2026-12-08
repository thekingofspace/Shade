use super::*;

static MOUNTING: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

#[test]
fn opening_a_packed_game_writes_nothing() {
    let _mounting = MOUNTING.lock();
    let folder = std::env::temp_dir().join(format!("shade-packed-{}", uuid::Uuid::new_v4()));
    let project = crate::project::Project::create(folder.join("source"), "Packed").unwrap();
    let data = folder.join("game");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::copy(project.file_path(), data.join(crate::project::PROJECT_FILE)).unwrap();
    let scene = project.scene_path(project.start_scene());
    let mut files = BTreeMap::new();
    files.insert(project.relative_path(&scene).unwrap(), std::fs::read(&scene).unwrap());
    files.insert(String::from(crate::project::SHARED_FILE), std::fs::read(project.shared_path()).unwrap());
    let key = random_key();
    write_pack(&data.join(PACK_FILE), &files, key).unwrap();
    mount(&data, key).unwrap();
    let opened = crate::project::Project::open(&data);
    let scenes = opened.as_ref().map(|opened| opened.scene_names()).unwrap_or_default();
    let loaded = opened.as_ref().is_ok_and(|opened| opened.load_scene(opened.start_scene(), None).is_ok());
    *MOUNTED.write() = None;
    let mut entries: Vec<String> = std::fs::read_dir(&data).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().to_string()).collect();
    entries.sort();
    let _ = std::fs::remove_dir_all(&folder);
    assert!(opened.is_ok());
    assert_eq!(scenes, vec![String::from("Main")]);
    assert!(loaded);
    assert_eq!(entries, vec![String::from(PACK_FILE), String::from(PAK_DIRECTORY), String::from(crate::project::PROJECT_FILE)]);
}

#[test]
fn packed_games_read_custom_classes_without_icons() {
    let _mounting = MOUNTING.lock();
    let folder = std::env::temp_dir().join(format!("shade-packed-classes-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut files = BTreeMap::new();
    files.insert(String::from("classes/PackedCrate.class"), b"class PackedCrate\nproperty Size: number = 4\nmethod Open(): string\n".to_vec());
    files.insert(String::from("classes/PackedCrate/unit.luau"), crate::scripting::compile_bytecode(b"function class.Open(self) return 'open' end").unwrap());
    files.insert(String::from("classes/Nested/PackedGem.class"), b"class PackedGem\ninherits PackedCrate\nproperty Grade: Enum.PackedGrade = High\n".to_vec());
    files.insert(String::from("classes/Nested/PackedGrade.enum"), b"enum PackedGrade\nLow\nHigh\n".to_vec());
    let key = random_key();
    write_pack(&folder.join(PACK_FILE), &files, key).unwrap();
    std::fs::create_dir_all(folder.join("classes/PackedCrate")).unwrap();
    std::fs::write(folder.join("classes/PackedCrate/icon.svg"), "<svg/>").unwrap();
    mount(&folder, key).unwrap();
    let sources = crate::custom::read_sources(&folder);
    *MOUNTED.write() = None;
    let _ = std::fs::remove_dir_all(&folder);
    let names: Vec<&str> = sources.classes.iter().map(|source| source.class_path.as_str()).collect();
    assert_eq!(names, ["classes/Nested/PackedGem.class", "classes/PackedCrate.class"]);
    assert_eq!(sources.enums.iter().map(|source| source.path.as_str()).collect::<Vec<_>>(), ["classes/Nested/PackedGrade.enum"]);
    assert!(sources.classes.iter().all(|source| source.icon_path.is_none()));
    let built = crate::custom::build(sources);
    assert!(built.diagnostics.is_empty(), "{:?}", built.diagnostics);
    let crate_class = built.classes.iter().find(|class| class.name == "PackedCrate").unwrap();
    assert!(crate_class.unit.is_some());
    assert_eq!(built.classes.iter().map(|class| class.name).collect::<Vec<_>>(), ["PackedCrate", "PackedGem"]);
}

#[test]
fn packed_project_settings_win_and_gate_the_splash() {
    let _mounting = MOUNTING.lock();
    let folder = std::env::temp_dir().join(format!("shade-packed-splash-{}", uuid::Uuid::new_v4()));
    let mut project = crate::project::Project::create(folder.join("source"), "Splash").unwrap();
    assert!(project.settings().show_splash);
    assert!(!crate::render::splash::wanted(&project));
    let data = folder.join("game");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::copy(project.file_path(), data.join(crate::project::PROJECT_FILE)).unwrap();
    let mut pack = |show_splash: bool| {
        project.set_settings(crate::project::ProjectSettings { show_splash, ..project.settings().clone() }).unwrap();
        let mut files = BTreeMap::new();
        files.insert(String::from(crate::project::PROJECT_FILE), std::fs::read(project.file_path()).unwrap());
        let key = random_key();
        write_pack(&data.join(PACK_FILE), &files, key).unwrap();
        mount(&data, key).unwrap();
        let opened = crate::project::Project::open(&data).unwrap();
        (opened.settings().show_splash, crate::render::splash::wanted(&opened))
    };
    let off = pack(false);
    let on = pack(true);
    *MOUNTED.write() = None;
    let unpacked = crate::project::Project::open(&data).unwrap();
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(off, (false, false));
    assert_eq!(on, (true, true));
    assert!(unpacked.settings().show_splash);
    assert!(!crate::render::splash::wanted(&unpacked));
}

#[test]
fn packs_round_trip_and_reject_wrong_keys() {
    let _mounting = MOUNTING.lock();
    let folder = std::env::temp_dir().join(format!("shade-pack-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut files = BTreeMap::new();
    files.insert(String::from("assets/textures/rock.png"), vec![7u8; 4096]);
    files.insert(String::from("scripts/Main/Main.luau"), b"print('hi')".to_vec());
    let key = random_key();
    write_pack(&folder.join(PACK_FILE), &files, key).unwrap();
    for file in [folder.join(PACK_FILE), pak_path(&folder, 1, None)] {
        let raw = std::fs::read(file).unwrap();
        assert!(!raw.windows(11).any(|window| window == b"print('hi')"));
    }
    assert!(mount(&folder, random_key()).is_err());
    assert_eq!(mount(&folder, key).unwrap(), 2);
    assert_eq!(read(&folder.join("scripts/Main/Main.luau")).unwrap(), b"print('hi')");
    assert_eq!(read(&folder.join("assets/textures/rock.png")).unwrap().len(), 4096);
    assert!(exists(&folder.join("assets/textures")));
    assert_eq!(files_under(&folder.join("assets")).unwrap(), vec![String::from("textures/rock.png")]);
    assert!(read(&folder.join("assets/missing.png")).is_err());
    *MOUNTED.write() = None;
    let _ = std::fs::remove_dir_all(&folder);
}

const KIB: u64 = 1024;
const MIB: u64 = 1024 * 1024;

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("shade-pak-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn noise(seed: u64, size: u64) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..size)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

fn game_files() -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    files.insert(String::from("project.shade"), br#"{"format":1,"name":"Paks"}"#.to_vec());
    files.insert(String::from("scripts/Main/Hello.luau"), b"print('hello')".to_vec());
    for index in 0..40u64 {
        files.insert(format!("assets/ui/icon_{index:02}.png"), noise(index, 250 * KIB));
    }
    files.insert(String::from("assets/textures/rock.png"), noise(100, MIB));
    files.insert(String::from("assets/video/intro.webm"), noise(200, 17 * MIB));
    files
}

fn sources(files: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, PackSource> {
    files.iter().map(|(path, bytes)| (path.clone(), PackSource::Bytes(bytes.clone()))).collect()
}

fn build_into(data: &Path, key: [u8; 32], cache: Option<&Path>, reuse: &[PathBuf], files: &BTreeMap<String, PackSource>) -> PackReport {
    build_packs(&PackBuild { data, key, cache, reuse, groups: &PakGroups::default() }, files, &|| false).unwrap()
}

fn snapshot(data: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    files.insert(String::from(PACK_FILE), std::fs::read(data.join(PACK_FILE)).unwrap());
    for entry in std::fs::read_dir(data.join(PAK_DIRECTORY)).unwrap().flatten() {
        files.insert(format!("{PAK_DIRECTORY}/{}", entry.file_name().to_string_lossy()), std::fs::read(entry.path()).unwrap());
    }
    files
}

fn changed(before: &BTreeMap<String, Vec<u8>>, after: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let mut names: Vec<String> = before.keys().chain(after.keys()).filter(|name| before.get(*name) != after.get(*name)).cloned().collect();
    names.sort();
    names.dedup();
    names
}

fn pak_names(ids: &[u32]) -> Vec<String> {
    ids.iter().map(|id| format!("{PAK_DIRECTORY}/{}", pak_file_name(*id, None))).collect()
}

fn with_index(ids: &[u32]) -> Vec<String> {
    let mut names = pak_names(ids);
    names.insert(0, String::from(PACK_FILE));
    names
}

fn read_all(data: &Path, files: &BTreeMap<String, Vec<u8>>) {
    for (path, bytes) in files {
        assert_eq!(&read(&data.join(path)).unwrap(), bytes, "{path}");
    }
}

#[test]
fn multi_pak_packs_round_trip_and_mount_reads_only_the_index() {
    let _mounting = MOUNTING.lock();
    let folder = scratch("round-trip");
    let files = game_files();
    let key = random_key();
    let report = build_into(&folder, key, None, &[], &sources(&files));
    assert_eq!((report.paks, report.written, report.reused, report.files), (5, 5, 0, files.len()));
    let names: Vec<String> = snapshot(&folder).into_keys().collect();
    assert_eq!(names, with_index(&[1, 2, 3, 4, 5]));
    assert!(std::fs::metadata(folder.join(PACK_FILE)).unwrap().len() < 16 * KIB, "the index holds no asset data");
    let raw = std::fs::read(pak_path(&folder, 1, None)).unwrap();
    assert!(raw.starts_with(PAK_MAGIC));
    assert!(!raw.windows(14).any(|window| window == b"print('hello')"));
    assert_eq!(mount(&folder, key).unwrap(), files.len());
    read_all(&folder, &files);
    assert_eq!(files_under(&folder.join("assets/ui")).unwrap().len(), 40);
    assert!(exists(&folder.join("assets/video")));
    assert!(mount(&folder, random_key()).is_err());
    *MOUNTED.write() = None;
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_missing_required_pak_stops_the_mount_but_a_pak_lost_later_only_fails_its_files() {
    let _mounting = MOUNTING.lock();
    let folder = scratch("missing");
    let files = game_files();
    let key = random_key();
    build_into(&folder, key, None, &[], &sources(&files));
    let rock = pak_path(&folder, 4, None);
    let saved = std::fs::read(&rock).unwrap();
    std::fs::remove_file(&rock).unwrap();
    let error = mount(&folder, key).unwrap_err();
    assert_eq!(error.to_string(), "Game data is incomplete: paks/0004.shadepak is missing. Verify the game files.");
    assert!(!is_mounted());
    std::fs::write(&rock, saved).unwrap();
    assert_eq!(mount(&folder, key).unwrap(), files.len());
    std::fs::remove_file(&rock).unwrap();
    let error = read(&folder.join("assets/textures/rock.png")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert!(error.to_string().contains("paks/0004.shadepak"), "{error}");
    let mut others = files.clone();
    others.remove("assets/textures/rock.png");
    read_all(&folder, &others);
    *MOUNTED.write() = None;
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn unchanged_rebuilds_are_byte_identical_and_reuse_paks() {
    let folder = scratch("identical");
    let files = sources(&game_files());
    let key = random_key();
    let cache = folder.join("game.shadecache");
    let first = folder.join("first");
    build_into(&first, key, Some(&cache), &[], &files);
    let original = snapshot(&first);
    let linked = folder.join("linked");
    let report = build_into(&linked, key, Some(&cache), std::slice::from_ref(&first), &files);
    assert_eq!((report.written, report.reused, report.fresh_layout), (0, 5, false));
    assert_eq!(snapshot(&linked), original);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        for id in 1..=5 {
            assert_eq!(std::fs::metadata(pak_path(&first, id, None)).unwrap().ino(), std::fs::metadata(pak_path(&linked, id, None)).unwrap().ino(), "pak {id} is hard-linked");
        }
    }
    let rewritten = folder.join("rewritten");
    let report = build_into(&rewritten, key, Some(&cache), &[], &files);
    assert_eq!((report.written, report.reused), (5, 0));
    assert_eq!(snapshot(&rewritten), original);
    let fresh = folder.join("fresh");
    let report = build_into(&fresh, key, None, &[], &files);
    assert!(report.fresh_layout);
    assert_eq!(snapshot(&fresh), original);
    let layout = Layout::load(&cache).unwrap();
    assert_eq!(layout.entries["assets/video/intro.webm"].pak, 5);
    assert_eq!(layout.paks[&2].members.len(), 32);
    assert_eq!(layout.paks[&3].members.len(), 8);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn changes_rewrite_only_their_paks_and_new_assets_get_new_paks() {
    let _mounting = MOUNTING.lock();
    let folder = scratch("changes");
    let mut files = game_files();
    let key = random_key();
    let cache = folder.join("game.shadecache");
    let mut previous = folder.join("build-0");
    build_into(&previous, key, Some(&cache), &[], &sources(&files));
    let mut step = 0;
    let mut rebuild = |files: &BTreeMap<String, Vec<u8>>| {
        step += 1;
        let next = folder.join(format!("build-{step}"));
        let before = snapshot(&previous);
        let report = build_into(&next, key, Some(&cache), std::slice::from_ref(&previous), &sources(files));
        let difference = changed(&before, &snapshot(&next));
        previous = next.clone();
        (next, report, difference)
    };

    files.insert(String::from("assets/ui/icon_05.png"), noise(1005, 250 * KIB));
    let (_, report, difference) = rebuild(&files);
    assert_eq!(difference, with_index(&[2]));
    assert_eq!((report.written, report.reused), (1, 4));

    files.insert(String::from("assets/ui/added.png"), noise(1006, 10 * KIB));
    let (_, report, difference) = rebuild(&files);
    assert_eq!(difference, with_index(&[6]));
    assert_eq!((report.paks, report.written, report.reused), (6, 1, 5));

    files.insert(String::from("assets/ui/icon_35.png"), noise(1035, 300 * KIB));
    let (_, report, difference) = rebuild(&files);
    assert_eq!(difference, with_index(&[3, 7]), "an asset that changes tier moves to a new pak");
    assert_eq!(report.written, 2);

    files.remove("assets/textures/rock.png");
    files.remove("assets/ui/icon_00.png");
    let (data, report, difference) = rebuild(&files);
    assert_eq!(difference, with_index(&[2, 4]));
    assert!(!pak_path(&data, 4, None).exists(), "a pak left empty disappears");
    assert_eq!((report.paks, report.written), (6, 1));

    files.insert(String::from("assets/textures/rock.png"), noise(100, MIB));
    let (data, _, difference) = rebuild(&files);
    assert_eq!(difference, with_index(&[8]), "pak ids are never reused");
    assert_eq!(mount(&data, key).unwrap(), files.len());
    read_all(&data, &files);
    assert!(read(&data.join("assets/ui/icon_00.png")).is_err());
    *MOUNTED.write() = None;
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_key_change_rewrites_every_pak() {
    let _mounting = MOUNTING.lock();
    let folder = scratch("rekey");
    let files = game_files();
    let cache = folder.join("game.shadecache");
    let first = folder.join("first");
    build_into(&first, random_key(), Some(&cache), &[], &sources(&files));
    let second = folder.join("second");
    let key = random_key();
    let report = build_into(&second, key, Some(&cache), std::slice::from_ref(&first), &sources(&files));
    assert_eq!((report.written, report.reused), (5, 0));
    assert_eq!(changed(&snapshot(&first), &snapshot(&second)), with_index(&[1, 2, 3, 4, 5]));
    assert_eq!(mount(&second, key).unwrap(), files.len());
    read_all(&second, &files);
    *MOUNTED.write() = None;
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn unchanged_files_are_not_hashed_again() {
    let folder = scratch("stamps");
    let source = folder.join("source");
    std::fs::create_dir_all(&source).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    let age = |path: &Path, time: std::time::SystemTime| std::fs::File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
    let mut files = BTreeMap::new();
    for (seed, name) in [(1, "a.png"), (2, "b.png")] {
        let path = source.join(name);
        std::fs::write(&path, noise(seed, 4 * KIB)).unwrap();
        age(&path, old);
        files.insert(format!("assets/{name}"), PackSource::File(path));
    }
    let key = random_key();
    let cache = folder.join("game.shadecache");
    let first = folder.join("first");
    build_into(&first, key, Some(&cache), &[], &files);
    assert!(Layout::load(&cache).unwrap().entries.values().all(|entry| entry.stamp.is_some()));
    let path = source.join("a.png");
    std::fs::write(&path, noise(99, 4 * KIB)).unwrap();
    age(&path, old);
    let report = build_into(&folder.join("second"), key, Some(&cache), std::slice::from_ref(&first), &files);
    assert_eq!(report.written, 0, "same size and modification time: the file is trusted without reading it");
    age(&path, old + std::time::Duration::from_secs(1));
    let report = build_into(&folder.join("third"), key, Some(&cache), std::slice::from_ref(&first), &files);
    assert_eq!(report.written, 1);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn single_file_packs_still_mount() {
    let _mounting = MOUNTING.lock();
    let folder = scratch("single-file");
    let mut files = BTreeMap::new();
    files.insert(String::from("assets/textures/rock.png"), noise(1, 4096));
    files.insert(String::from("scripts/Main/Main.luau"), b"print('hi')".to_vec());
    let key = random_key();
    let cipher = ChaCha20Poly1305::new(&Key::from(key));
    let nonce = || -> [u8; 12] { random_key()[..12].try_into().unwrap() };
    let mut blobs = Vec::new();
    let mut entries = BTreeMap::new();
    for (path, bytes) in &files {
        let blob_nonce = nonce();
        let sealed = cipher.encrypt(&Nonce::from(blob_nonce), Payload { msg: &lz4_flex::compress_prepend_size(bytes), aad: path.as_bytes() }).unwrap();
        entries.insert(path.clone(), SingleFileEntry { offset: blobs.len() as u64, length: sealed.len() as u64, nonce: blob_nonce });
        blobs.extend_from_slice(&sealed);
    }
    let index_nonce = nonce();
    let index = lz4_flex::compress_prepend_size(&serde_json::to_vec(&entries).unwrap());
    let sealed_index = cipher.encrypt(&Nonce::from(index_nonce), Payload { msg: &index, aad: INDEX_LABEL }).unwrap();
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&SINGLE_FILE_VERSION.to_le_bytes());
    out.extend_from_slice(&index_nonce);
    out.extend_from_slice(&(sealed_index.len() as u64).to_le_bytes());
    out.extend_from_slice(&sealed_index);
    out.extend_from_slice(&blobs);
    std::fs::write(folder.join(PACK_FILE), out).unwrap();
    assert!(mount(&folder, random_key()).is_err());
    assert_eq!(mount(&folder, key).unwrap(), 2);
    read_all(&folder, &files);
    assert_eq!(files_under(&folder.join("assets")).unwrap(), vec![String::from("textures/rock.png")]);
    *MOUNTED.write() = None;
    let _ = std::fs::remove_dir_all(&folder);
}

fn items(list: &[(String, u64)]) -> BTreeMap<String, Item> {
    list.iter().map(|(path, size)| (path.clone(), Item { size: *size, hash: *blake3::hash(path.as_bytes()).as_bytes() })).collect()
}

fn recorded(plan: &Plan, items: &BTreeMap<String, Item>, key: [u8; 32]) -> Layout {
    let mut layout = Layout { format: LAYOUT_FORMAT, key, next_pak: plan.next_pak, ..Layout::default() };
    for (id, pak) in &plan.paks {
        layout.paks.insert(*id, PakRecord { tier: pak.tier, lane: pak.lane, name: pak.name.clone(), required: pak.required, content: [0; 32], length: 0, members: pak.members.clone() });
        for member in &pak.members {
            let item = items[member];
            layout.entries.insert(member.clone(), EntryRecord { pak: *id, size: item.size, hash: item.hash, offset: 0, length: 0, nonce: [0; 12], stamp: None });
        }
    }
    assert!(layout.is_consistent());
    layout
}

fn shape(plan: &Plan) -> Vec<(u32, Tier, Lane, usize, bool)> {
    plan.paks.iter().map(|(id, pak)| (*id, pak.tier, pak.lane, pak.members.len(), pak.dirty)).collect()
}

#[test]
fn tiers_follow_plain_size_and_fill_paks_in_path_order() {
    assert_eq!(Tier::of(0), Tier::Small);
    assert_eq!(Tier::of(SMALL_ASSET - 1), Tier::Small);
    assert_eq!(Tier::of(SMALL_ASSET), Tier::Medium);
    assert_eq!(Tier::of(LARGE_ASSET - 1), Tier::Medium);
    assert_eq!(Tier::of(LARGE_ASSET), Tier::Large);
    assert_eq!(Lane::of("assets/ui/a.png"), Lane::Assets);
    assert_eq!(Lane::of("assetsfoo/a.png"), Lane::Data);
    assert_eq!(Lane::of("scripts/Main/a.luau"), Lane::Data);
    let key = [7u8; 32];
    let mut list: Vec<(String, u64)> = (0..100).map(|index| (format!("assets/small/{index:03}.png"), 100 * KIB)).collect();
    list.extend((0..5).map(|index| (format!("assets/medium/{index}.png"), 10 * MIB)));
    list.extend((0..2).map(|index| (format!("assets/large/{index}.webm"), 20 * MIB)));
    list.push((String::from("scenes/Main.shadescene"), 2 * MIB));
    list.push((String::from("project.shade"), KIB));
    let items = items(&list);
    let fresh = plan(None, &items, &key, &PakGroups::default());
    assert_eq!(
        shape(&fresh),
        [
            (1, Tier::Small, Lane::Data, 1, true),
            (2, Tier::Medium, Lane::Data, 1, true),
            (3, Tier::Small, Lane::Assets, 81, true),
            (4, Tier::Small, Lane::Assets, 19, true),
            (5, Tier::Medium, Lane::Assets, 3, true),
            (6, Tier::Medium, Lane::Assets, 2, true),
            (7, Tier::Large, Lane::Assets, 1, true),
            (8, Tier::Large, Lane::Assets, 1, true),
        ]
    );
    assert_eq!(fresh.paks[&3].members.first().map(String::as_str), Some("assets/small/000.png"));
    assert_eq!(fresh.paks[&4].members.first().map(String::as_str), Some("assets/small/081.png"));
    assert_eq!(fresh.next_pak, 9);
    let layout = recorded(&fresh, &items, key);
    let again = plan(Some(&layout), &items, &key, &PakGroups::default());
    assert!(again.paks.values().all(|pak| !pak.dirty));
    assert_eq!(again.paks.keys().collect::<Vec<_>>(), fresh.paks.keys().collect::<Vec<_>>());
    assert!(plan(Some(&layout), &items, &[8u8; 32], &PakGroups::default()).paks.values().all(|pak| pak.dirty));
}

#[test]
fn changed_assets_stay_in_their_pak_until_it_outgrows_its_cap() {
    let key = [1u8; 32];
    let list: Vec<(String, u64)> = (0..10).map(|index| (format!("assets/a/{index}.png"), 200 * KIB)).collect();
    let mut current = items(&list);
    let layout = recorded(&plan(None, &current, &key, &PakGroups::default()), &current, key);
    for item in current.values_mut() {
        item.hash[0] ^= 1;
    }
    current.get_mut("assets/a/3.png").unwrap().size = 250 * KIB;
    assert_eq!(shape(&plan(Some(&layout), &current, &key, &PakGroups::default())), [(1, Tier::Small, Lane::Assets, 10, true)]);
    let mut full = BTreeMap::new();
    for index in 0..50u8 {
        full.insert(format!("assets/b/{index:02}.png"), Item { size: 160 * KIB, hash: [index; 32] });
    }
    let layout = recorded(&plan(None, &full, &key, &PakGroups::default()), &full, key);
    assert_eq!(layout.paks[&1].members.len(), 50);
    for index in 0..40 {
        let item = full.get_mut(&format!("assets/b/{index:02}.png")).unwrap();
        item.size = 250 * KIB;
        item.hash[1] = 99;
    }
    let outgrown = plan(Some(&layout), &full, &key, &PakGroups::default());
    let total: u64 = outgrown.paks[&1].members.iter().map(|member| full[member].size).sum();
    assert!(total <= SMALL_PAK + SMALL_PAK / 4, "{total}");
    assert_eq!(shape(&outgrown), [(1, Tier::Small, Lane::Assets, 44, true), (2, Tier::Small, Lane::Assets, 6, true)]);
    let moved: Vec<String> = (34..40).map(|index| format!("assets/b/{index}.png")).collect();
    assert_eq!(outgrown.paks[&2].members, moved);
}

fn meta(folder: &str, text: &str) -> MetaSource {
    MetaSource { folder: folder.to_string(), file: PathBuf::from(folder).join(META_FILE), shown: format!("{folder}/{META_FILE}"), text: text.to_string() }
}

fn dlc_groups(required: bool, name: &str) -> PakGroups {
    PakGroups::resolve(vec![
        meta("assets/dlc/forest", &format!(r#"{{"name": "{name}", "required": {required}}}"#)),
        meta("assets/levels/one", r#"{"name": "level-one"}"#),
    ])
    .unwrap()
}

fn grouped_files() -> BTreeMap<String, Vec<u8>> {
    let mut files = game_files();
    files.insert(String::from("assets/dlc/forest/forest.json"), br#"{"dlc":"forest"}"#.to_vec());
    files.insert(String::from("assets/dlc/forest/trees.png"), noise(300, 2 * MIB));
    files.insert(String::from("assets/dlc/forest/flyover.webm"), noise(301, 17 * MIB));
    files.insert(String::from("assets/levels/one/a.png"), noise(302, KIB));
    files.insert(String::from("assets/levels/one/b.png"), noise(303, 300 * KIB));
    files
}

fn build_grouped(data: &Path, key: [u8; 32], cache: Option<&Path>, reuse: &[PathBuf], files: &BTreeMap<String, Vec<u8>>, groups: &PakGroups) -> PackReport {
    build_packs(&PackBuild { data, key, cache, reuse, groups }, &sources(files), &|| false).unwrap()
}

#[test]
fn meta_files_name_groups_and_nested_groups_inherit_required() {
    let groups = PakGroups::resolve(vec![
        meta("assets/dlc", r#"{"name": "forest_dlc", "required": false}"#),
        meta("assets/dlc/extras", ""),
        meta("assets/dlc/core", r#"{"required": true}"#),
        meta("assets/levels/one", "{\n  \"name\": \"level-one\"\n}\n"),
    ])
    .unwrap();
    let resolved: Vec<(&str, &str, bool)> = groups.groups().map(|group| (group.folder.as_str(), group.name.as_str(), group.required)).collect();
    assert_eq!(
        resolved,
        [
            ("assets/dlc", "forest_dlc", false),
            ("assets/dlc/core", "assets-dlc-core", true),
            ("assets/dlc/extras", "assets-dlc-extras", false),
            ("assets/levels/one", "level-one", true),
        ]
    );
    let name = |path: &str| groups.group_of(path).map(|group| group.name.clone());
    assert_eq!(name("assets/dlc/trees/oak.png").as_deref(), Some("forest_dlc"));
    assert_eq!(name("assets/dlc/extras/deep/fern.png").as_deref(), Some("assets-dlc-extras"));
    assert_eq!(name("assets/dlcx/oak.png"), None);
    assert_eq!(name("scripts/dlc/a.luau"), None);
    assert_eq!(automatic_name("assets/my level/1"), "assets-my_level-1");
    assert!(automatic_name(&format!("assets/{}", "x".repeat(100))).len() <= groups::NAME_LIMIT);
}

#[test]
fn invalid_meta_files_report_their_file_and_line() {
    let errors = PakGroups::resolve(vec![
        meta("assets/a", "{\n  \"name\": \"one\",\n  \"requird\": false\n}"),
        meta("assets/c", r#"{"name": "one"}"#),
        meta("assets/d", "{\n  \"name\": \"One\"\n}"),
        meta("assets/e", r#"{"name": 5}"#),
        meta("assets/f", "{\n\n  \"name\": \"1234\"\n}"),
        meta("assets/g", r#"{"name": "bad name"}"#),
        meta("assets/h", r#"{"name": "COM1"}"#),
        meta("assets/i", "{ not json"),
        meta("assets/x y", ""),
        meta("assets/x_y", ""),
    ])
    .unwrap_err();
    let places: Vec<(&str, u32)> = errors.iter().map(|error| (error.shown.as_str(), error.line)).collect();
    assert_eq!(
        places,
        [
            ("assets/a/.meta", 3),
            ("assets/d/.meta", 2),
            ("assets/e/.meta", 1),
            ("assets/f/.meta", 3),
            ("assets/g/.meta", 1),
            ("assets/h/.meta", 1),
            ("assets/i/.meta", 1),
            ("assets/x_y/.meta", 1),
        ]
    );
    let text: Vec<String> = errors.iter().map(ToString::to_string).collect();
    assert!(text[0].starts_with("assets/a/.meta:3: not a valid .meta file: unknown field `requird`"), "{}", text[0]);
    assert!(text[1].contains("\"One\" is already used by assets/c/.meta"), "{}", text[1]);
    assert!(text[3].contains("only digits"), "{}", text[3]);
    assert!(text[4].contains("' '"), "{}", text[4]);
    assert!(text[5].contains("reserved"), "{}", text[5]);
    assert!(text[7].contains("automatic pak name \"assets-x_y\" is already used by assets/x y/.meta"), "{}", text[7]);
}

#[test]
fn grouped_assets_share_one_named_pak_whatever_their_size() {
    let _mounting = MOUNTING.lock();
    let folder = scratch("groups");
    let files = grouped_files();
    let key = random_key();
    let report = build_grouped(&folder, key, None, &[], &files, &dlc_groups(false, "forest_dlc"));
    assert_eq!(report.paks, 7);
    let names: Vec<String> = snapshot(&folder).into_keys().collect();
    let expected: Vec<String> = [PACK_FILE, "paks/0003.shadepak", "paks/0004.shadepak", "paks/0005.shadepak", "paks/0006.shadepak", "paks/0007.shadepak", "paks/forest_dlc.shadepak", "paks/level-one.shadepak"]
        .map(String::from)
        .to_vec();
    assert_eq!(names, expected);
    assert_eq!(mount(&folder, key).unwrap(), files.len());
    read_all(&folder, &files);
    let listed: Vec<(String, bool, bool)> = paks().into_iter().map(|pak| (pak.name, pak.required, pak.installed)).collect();
    assert_eq!(&listed[..3], [(String::from("forest_dlc"), false, true), (String::from("level-one"), true, true), (String::from("0003"), true, true)]);
    assert!(is_pak_installed("forest_dlc") && is_pak_installed("0003") && !is_pak_installed("missing"));
    *MOUNTED.write() = None;
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn optional_paks_may_be_missing_and_required_ones_may_not() {
    let _mounting = MOUNTING.lock();
    let folder = scratch("optional");
    let files = grouped_files();
    let key = random_key();
    build_grouped(&folder, key, None, &[], &files, &dlc_groups(false, "forest_dlc"));
    let dlc = pak_path(&folder, 1, Some("forest_dlc"));
    let saved = std::fs::read(&dlc).unwrap();
    std::fs::remove_file(&dlc).unwrap();
    assert_eq!(mount(&folder, key).unwrap(), files.len());
    let json = folder.join("assets/dlc/forest/forest.json");
    assert!(!exists(&json) && !is_file(&json));
    assert!(!exists(&folder.join("assets/dlc")));
    assert_eq!(files_under(&folder.join("assets/dlc")).unwrap(), Vec::<String>::new());
    assert!(files_under(&folder.join("assets")).unwrap().iter().any(|path| path == "levels/one/a.png"));
    let error = read(&json).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert_eq!(error.to_string(), "assets/dlc/forest/forest.json is in paks/forest_dlc.shadepak, which is not installed");
    assert!(!is_pak_installed("forest_dlc"));
    assert!(is_file(&folder.join("assets/levels/one/a.png")));
    std::fs::write(&dlc, saved).unwrap();
    std::thread::sleep(PRESENCE_TTL + std::time::Duration::from_millis(100));
    assert!(is_file(&json) && is_pak_installed("forest_dlc"), "a pak installed while the game runs shows up");
    assert_eq!(read(&json).unwrap(), files["assets/dlc/forest/forest.json"]);
    *MOUNTED.write() = None;
    std::fs::remove_file(pak_path(&folder, 2, Some("level-one"))).unwrap();
    let error = mount(&folder, key).unwrap_err();
    assert_eq!(error.to_string(), "Game data is incomplete: paks/level-one.shadepak is missing. Verify the game files.");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn group_paks_change_only_when_their_members_change() {
    let folder = scratch("group-updates");
    let mut files = grouped_files();
    let key = random_key();
    let cache = folder.join("game.shadecache");
    let mut previous = folder.join("build-0");
    build_grouped(&previous, key, Some(&cache), &[], &files, &dlc_groups(false, "forest_dlc"));
    let mut step = 0;
    let mut rebuild = |files: &BTreeMap<String, Vec<u8>>, groups: &PakGroups| {
        step += 1;
        let next = folder.join(format!("build-{step}"));
        let before = snapshot(&previous);
        let report = build_grouped(&next, key, Some(&cache), std::slice::from_ref(&previous), files, groups);
        let difference = changed(&before, &snapshot(&next));
        previous = next;
        (report, difference)
    };
    let (report, difference) = rebuild(&files, &dlc_groups(false, "forest_dlc"));
    assert_eq!((report.written, difference.len()), (0, 0));

    files.insert(String::from("assets/dlc/forest/trees.png"), noise(400, 2 * MIB));
    let (report, difference) = rebuild(&files, &dlc_groups(false, "forest_dlc"));
    assert_eq!(difference, [PACK_FILE, "paks/forest_dlc.shadepak"]);
    assert_eq!(report.written, 1);

    let (report, difference) = rebuild(&files, &dlc_groups(true, "forest_dlc"));
    assert_eq!((report.written, difference), (0, vec![String::from(PACK_FILE)]), "changing required only changes the index");

    let icon = files.remove("assets/ui/icon_39.png").unwrap();
    files.insert(String::from("assets/dlc/forest/icon_39.png"), icon);
    let (report, difference) = rebuild(&files, &dlc_groups(true, "forest_dlc"));
    assert_eq!(difference, [PACK_FILE, "paks/0005.shadepak", "paks/forest_dlc.shadepak"]);
    assert_eq!(report.written, 2);

    let (_, difference) = rebuild(&files, &dlc_groups(true, "forest"));
    assert_eq!(difference, [PACK_FILE, "paks/forest.shadepak", "paks/forest_dlc.shadepak"], "a renamed group is a new pak");
    let layout = Layout::load(&cache).unwrap();
    assert_eq!(layout.entries["assets/dlc/forest/trees.png"].pak, 8);
    assert_eq!(layout.paks[&8].name.as_deref(), Some("forest"));

    let (_, difference) = rebuild(&files, &PakGroups::default());
    assert_eq!(difference, [PACK_FILE, "paks/0009.shadepak", "paks/0010.shadepak", "paks/0011.shadepak", "paks/forest.shadepak", "paks/level-one.shadepak"]);
    let _ = std::fs::remove_dir_all(&folder);
}
