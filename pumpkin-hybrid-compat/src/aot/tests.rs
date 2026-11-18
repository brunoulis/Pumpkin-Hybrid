use super::{bytecode, execute};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[test]
#[ignore = "set PUMPKIN_AOT_BUKKIT_JAR to the original HNoJoinMessage 1.0.0 JAR"]
fn bukkit_handler_effect_is_determined_by_bytecode() {
    use super::{BukkitEvent, prepare_bukkit};
    use cafebabe::bytecode::Opcode;

    let jar = PathBuf::from(std::env::var_os("PUMPKIN_AOT_BUKKIT_JAR").unwrap());
    let scratch = tempfile::tempdir().unwrap();
    let cache = scratch.path().join("cache");
    let original = prepare_bukkit(&jar, &cache).unwrap();
    assert!(!original.cache_hit);
    assert!(original.suppresses(BukkitEvent::Join).unwrap());
    assert!(original.suppresses(BukkitEvent::Quit).unwrap());
    assert!(prepare_bukkit(&jar, &cache).unwrap().cache_hit);

    let source = fs::File::open(&jar).unwrap();
    let mut archive = zip::ZipArchive::new(source).unwrap();
    let class_path = "com/hnojoinmessage/HNoJoinMessage.class";
    let mut class = read_zip_file(&mut archive, class_path);
    let descriptor = read_zip_file(&mut archive, "plugin.yml");
    let parsed = cafebabe::parse_class(&class).unwrap();
    let handler = parsed.methods.iter().find(|m| m.name == "onJoin").unwrap();
    let body = super::bytecode::code_body(handler).unwrap();
    let start = body.code.as_ptr() as usize - class.as_ptr() as usize;
    assert!(matches!(
        body.bytecode.as_ref().unwrap().opcodes[2].1,
        Opcode::Invokevirtual(_)
    ));

    let mut bad = class.clone();
    bad[start] = 0x03; // iconst_0 instead of aload_1
    let invalid = scratch.path().join("invalid.jar");
    write_plugin(&invalid, &[("plugin.yml", &descriptor), (class_path, &bad)]);
    let error = prepare_bukkit(&invalid, &cache).err().unwrap().to_string();
    assert!(error.contains("onJoin") && error.contains("@0"), "{error}");

    let paper = scratch.path().join("paper.jar");
    write_plugin(
        &paper,
        &[
            ("plugin.yml", &descriptor),
            (class_path, &class),
            ("paper-plugin.yml", b"name: PaperPlugin\n"),
        ],
    );
    let error = prepare_bukkit(&paper, &cache).err().unwrap().to_string();
    assert!(error.contains("paper-plugin.yml"), "{error}");

    class[start..start + 5].fill(0); // Replace the setter with nop instructions.
    let changed = scratch.path().join("changed.jar");
    write_plugin(
        &changed,
        &[("plugin.yml", &descriptor), (class_path, &class)],
    );
    let replacement = prepare_bukkit(&changed, &cache).unwrap();
    assert_ne!(replacement.module, original.module);
    assert!(!replacement.suppresses(BukkitEvent::Join).unwrap());
    assert!(replacement.suppresses(BukkitEvent::Quit).unwrap());
    assert!(original.suppresses(BukkitEvent::Join).unwrap());
}

fn read_zip_file(archive: &mut zip::ZipArchive<fs::File>, path: &str) -> Vec<u8> {
    use std::io::Read;

    let mut bytes = Vec::new();
    archive
        .by_name(path)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    bytes
}

fn write_plugin(path: &Path, entries: &[(&str, &[u8])]) {
    let mut archive = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for &(name, bytes) in entries {
        archive
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        archive.write_all(bytes).unwrap();
    }
    archive.finish().unwrap();
}

#[test]
#[ignore = "set PUMPKIN_AOT_TEST_JAR to the original Teleport Commands 1.3.5 JAR"]
fn prepared_method_runs_after_jar_and_cache_are_removed() {
    let jar = PathBuf::from(std::env::var_os("PUMPKIN_AOT_TEST_JAR").unwrap());
    let instance = tempfile::tempdir().unwrap();
    let copy = instance.path().join("mod.jar");
    let cache = instance.path().join("cache");
    fs::copy(jar, &copy).unwrap();

    let prepared = super::prepare(&copy, &cache).unwrap();
    fs::remove_file(copy).unwrap();
    fs::remove_dir_all(cache).unwrap();

    assert_eq!(
        prepared.invoke(Some([-0.01, -2.5, 44.999])).unwrap(),
        Some([-1, -2, 44])
    );
    assert_eq!(prepared.invoke(None).unwrap(), None);
    assert_eq!(
        prepared.invoke(Some([12.5, 49.0, 12.5])).unwrap(),
        Some([12, 49, 12])
    );
}

#[test]
#[ignore = "set PUMPKIN_AOT_TEST_JAR to the original Teleport Commands 1.3.5 JAR"]
fn original_jar_matches_java_reference() {
    let jar = PathBuf::from(std::env::var_os("PUMPKIN_AOT_TEST_JAR").unwrap());
    let cache = tempfile::tempdir().unwrap();
    for (index, (input, expected)) in [
        ([12.5, 49.0, 12.5], [12, 49, 12]),
        ([-0.01, -2.5, 44.999], [-1, -2, 44]),
        ([-0.0, 2.5, 0.0], [0, 3, 0]),
        ([1.9, 2_147_483_648.0, -1.01], [1, i32::MIN, -2]),
        ([f64::NAN; 3], [0; 3]),
        (
            [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY],
            [i32::MAX, -1, i32::MIN],
        ),
        (
            [f64::NEG_INFINITY, f64::NEG_INFINITY, f64::INFINITY],
            [i32::MIN, 0, i32::MAX],
        ),
        (
            [-1.0, f64::from_bits(0.5_f64.to_bits() - 1), 1.0],
            [-1, 0, 1],
        ),
        (
            [0.0, f64::from_bits((-0.5_f64).to_bits() + 1), 0.0],
            [0, -1, 0],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let run = execute(&jar, cache.path(), Some(input)).unwrap();
        assert_eq!(run.value, Some(expected));
        assert_eq!(run.cache_hit, index > 0);
    }
    assert_eq!(execute(&jar, cache.path(), None).unwrap().value, None);
}

#[test]
#[ignore = "set PUMPKIN_AOT_TEST_JAR to the original Teleport Commands 1.3.5 JAR"]
fn changes_in_bytecode_change_native_output_and_invalidate_cache() {
    use cafebabe::bytecode::Opcode;

    let jar = PathBuf::from(std::env::var_os("PUMPKIN_AOT_TEST_JAR").unwrap());
    let scratch = tempfile::tempdir().unwrap();
    let cache = scratch.path().join("cache");
    let input = Some([-0.01, -2.5, 44.999]);
    let base = execute(&jar, &cache, input).unwrap();
    let mut bytes = bytecode::read_class(fs::File::open(&jar).unwrap()).unwrap();
    let class = cafebabe::parse_class(&bytes).unwrap();
    let code = bytecode::method_code(&class).unwrap();
    let start = code.code.as_ptr() as usize - bytes.as_ptr() as usize;
    let [first, _, last] = code
        .bytecode
        .as_ref()
        .unwrap()
        .opcodes
        .iter()
        .filter_map(|(offset, op)| matches!(op, Opcode::Invokevirtual(_)).then_some(start + offset))
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    bytes.copy_within(last + 1..last + 3, first + 1);

    let modified = scratch.path().join("modified.jar");
    make_jar(&modified, &bytes);
    let variant = execute(&modified, &cache, input).unwrap();
    assert_ne!(variant.module, base.module);
    assert!(!variant.cache_hit);
    assert_eq!(variant.value, Some([44, -2, 44]));

    let invalid = scratch.path().join("invalid.jar");
    bytes[start + 3] = 0x8e; // d2i cannot pop the uninitialized BlockPos from this stack.
    make_jar(&invalid, &bytes);
    let error = execute(&invalid, &cache, input).err().unwrap().to_string();
    assert!(error.contains("roundedBlockPos") && error.contains("bytecode @3: D2i"));
    assert_eq!(
        fs::read_dir(&cache)
            .unwrap()
            .filter_map(std::result::Result::ok)
            .filter(|entry| entry.path().join("module.so").exists())
            .count(),
        2
    );
    assert!(execute(&jar, &cache, input).unwrap().cache_hit);

    fs::write(&base.module, b"corrupted ELF").unwrap();
    let repaired = execute(&jar, &cache, input).unwrap();
    assert!(!repaired.cache_hit);
    assert_eq!(repaired.value, base.value);
    assert!(execute(&modified, &cache, input).unwrap().cache_hit);
}

fn make_jar(path: &Path, class: &[u8]) {
    let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
    writer
        .start_file(
            format!("{}.class", bytecode::CLASS),
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
    writer.write_all(class).unwrap();
    writer.finish().unwrap();
}
