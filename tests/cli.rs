// rexpect does not work on Windows.
#![cfg(not(target_os = "windows"))]

use rexpect::session::{PtyReplSession, spawn_command};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/** Return the path to a test data file. */
fn data_path(filename: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join(filename)
        .to_str()
        .unwrap()
        .to_string()
}

/** Return the path to the h5sh executable. */
fn exe_path() -> String {
    escargot::CargoBuild::new()
        .current_release()
        .current_target()
        .bin("h5sh")
        .run()
        .unwrap()
        .path()
        .to_str()
        .unwrap()
        .to_string()
}

/** Launch h5sh as an interactive PTY session. */
fn launch_h5sh() -> PtyReplSession {
    launch_h5sh_with_args(&[])
}

fn launch_h5sh_with_args(arguments: &[&str]) -> PtyReplSession {
    let mut cmd = Command::new(exe_path());
    cmd.arg(data_path("test.h5"))
        .arg("--color=never")
        .env("COLUMNS", "80");
    for arg in arguments {
        cmd.arg(arg);
    }

    let mut h5sh = PtyReplSession::new(spawn_command(cmd, Some(200)).unwrap(), "$".to_owned())
        // h5sh echoes the input back to stdout
        .echo_on(true)
        .quit_command(Some("exit".to_owned()));
    h5sh.wait_for_prompt().unwrap();
    h5sh
}

fn launch_h5sh_in_batch_mode(actions: &str) -> Output {
    let mut cmd = Command::new(exe_path());
    cmd.arg(data_path("test.h5"))
        .arg(format!("-c {actions}"))
        .arg("--color=never")
        .env("COLUMNS", "80")
        .output()
        .expect("Failed to execute command")
}

/** Run a command in an interactive h5py session and return the output. */
fn send_command(session: &mut PtyReplSession, command: &str) -> String {
    session.send_line(command).unwrap();
    session.wait_for_prompt().unwrap();
    let input_line = session.read_line().unwrap();
    assert!(input_line.contains(command));
    session.read_line().unwrap()
}

/** Run a command that produces no output in an interactive h5py session. */
fn send_command_no_output(session: &mut PtyReplSession, command: &str) {
    session.send_line(command).unwrap();
    session.wait_for_prompt().unwrap();
    let input_line = session.read_line().unwrap();
    assert!(input_line.contains(command));
}

fn read_all_lines(session: &mut PtyReplSession) -> Vec<String> {
    let mut lines = Vec::new();
    loop {
        match session.read_line() {
            Ok(line) => lines.push(line),
            Err(rexpect::error::Error::Timeout { .. }) => break,
            Err(e) => panic!("Error reading line: {:?}", e),
        }
    }
    lines
}

/** Assert that the given output contains the expected string. */
fn assert_output_contains(actual: impl AsRef<str>, expected: &str) {
    let actual = actual.as_ref();
    assert!(
        actual.contains(expected),
        "Expected output to contain '{expected}', but got:\nvvv\n{actual}\n^^^\n"
    );
}

fn assert_output_lines(actual: Vec<impl AsRef<str>>, expected: Vec<&str>) {
    for (a, e) in actual.iter().zip(expected.iter()) {
        assert!(
            a.as_ref().starts_with(e),
            "Expected '{}' to  start with '{e}'",
            a.as_ref()
        );
    }
}

#[test]
fn cd_and_pwd() {
    let mut h5sh = launch_h5sh();
    assert_output_contains(send_command(&mut h5sh, "pwd"), "/");
    // Can go to subgroup
    send_command_no_output(&mut h5sh, "cd base");
    assert_output_contains(send_command(&mut h5sh, "pwd"), "/base");
    // Can go up
    send_command_no_output(&mut h5sh, "cd ..");
    assert_output_contains(send_command(&mut h5sh, "pwd"), "/");
    // Can go up from root without error
    send_command_no_output(&mut h5sh, "cd ..");
    assert_output_contains(send_command(&mut h5sh, "pwd"), "/");
    // Can go to nested group
    send_command_no_output(&mut h5sh, "cd base/sub-group");
    assert_output_contains(send_command(&mut h5sh, "pwd"), "/base/sub-group");
    // Looped path gets resolved
    send_command_no_output(&mut h5sh, "cd ../sub-group/./../../base");
    assert_output_contains(send_command(&mut h5sh, "pwd"), "/base");
    // Without argument goes to root
    send_command_no_output(&mut h5sh, "cd");
    assert_output_contains(send_command(&mut h5sh, "pwd"), "/");
}

#[test]
fn ls_from_root() {
    let mut h5sh = launch_h5sh();
    assert_output_contains(send_command(&mut h5sh, "ls"), "base");

    send_command_no_output(&mut h5sh, "ls base");
    let output = read_all_lines(&mut h5sh);
    assert_eq!(
        output,
        vec![
            "arrays/    g_empty/    long_array  short       sub-group/",
            "booleans/  label-utf8  multi_ref   single_ref",
        ]
    );
}

#[test]
fn ls_l() {
    let mut h5sh = launch_h5sh();
    send_command_no_output(&mut h5sh, "ls -l base");
    let output = read_all_lines(&mut h5sh);

    let expected_lines = [
        "            grp          arrays/",
        "            grp          booleans/",
        "            grp          g_empty/",
        "()     16B  utf-8        label-utf8 This is a UTF-8 dataset",
        "(1030)  8Ki f64          long_array [0, 1, 2, 3, 4, 5, 6, 7 ...",
        "(3)    24B  ref (object) multi_ref  [/base/label-utf8, /base/booleans, /b ...",
        "()      6B  ascii(6)     short      shorty",
        "()      8B  ref (object) single_ref /base/arrays/all_normal_f32",
        "            grp          sub-group/",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }
}

#[test]
fn ls_l_bad_refs() {
    let mut h5sh = launch_h5sh();
    send_command_no_output(&mut h5sh, "ls -l bad_refs");
    let output = read_all_lines(&mut h5sh);

    let expected_lines = [
        "()   8B  ref (object) dangling <H5Rget_obj_type2(): can't retrieve object ...",
        "(2) 16B  ref (object) null     [NULL, /base/arrays/all_normal_f32]",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }
}

#[test]
fn ls_l_dim_scales() {
    let mut h5sh = launch_h5sh();
    send_command_no_output(&mut h5sh, "ls -l dim_scales");
    let output = read_all_lines(&mut h5sh);

    let expected_lines = [
        "(3, 2) 48B  i64 d1 [...]",
        "(2)    16B  i64 d2 [-5, -5]",
        "(3)    24B  i64 x  [0, 1, 2]",
        "(3)    24B  i64 x2 [0, 2, 4]",
        "(2)    16B  i64 y  [0, -1]",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }
}

#[test]
fn ls_empty_group() {
    let mut h5sh = launch_h5sh();
    send_command_no_output(&mut h5sh, "cd base/g_empty");
    send_command_no_output(&mut h5sh, "ls");
    assert_eq!(read_all_lines(&mut h5sh), Vec::<String>::new());
}

#[test]
fn attr() {
    let mut h5sh = launch_h5sh();
    send_command_no_output(&mut h5sh, "a base/sub-group");
    let output = read_all_lines(&mut h5sh);

    let expected_lines = vec![
        "(4) 32B  i64   array@ [1, 2, 5, 6]",
        "()  16B  ascii ascii@ English only",
        "()  16B  utf-8 class@ TestGroup",
    ];
    assert_output_lines(output, expected_lines);
}

#[test]
fn attr_dim_scales() {
    let mut h5sh = launch_h5sh();

    send_command_no_output(&mut h5sh, "a dim_scales/d1");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = vec![
        "(2) 32B  ascii          DIMENSION_LABELS@ [, ly]",
        "(2) 32B  [ref (object)] DIMENSION_LIST@   [(/dim_scales/x, /dim_scales/x2) ...",
    ];
    assert_output_lines(output, expected_lines);

    send_command_no_output(&mut h5sh, "a dim_scales/x");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = vec![
        "()  16B  ascii(16)           CLASS@          DIMENSION_SCALE",
        "()   3B  ascii(3)            NAME@           xx",
        "(2) 32B  {ref (object), u32} REFERENCE_LIST@ HDF5 error: 'dtype not supported: {ref (object), u32}'",
    ];
    assert_output_lines(output, expected_lines);

    send_command_no_output(&mut h5sh, "a dim_scales/x2");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = vec![
        "()  16B  ascii(16)           CLASS@          DIMENSION_SCALE",
        "()   1B  ascii(1)            NAME@           ",
        "(1) 16B  {ref (object), u32} REFERENCE_LIST@ HDF5 error: 'dtype not supported: {ref (object), u32}'",
    ];
    assert_output_lines(output, expected_lines);

    send_command_no_output(&mut h5sh, "a dim_scales/y");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = vec![
        "()  16B  ascii(16)           CLASS@          DIMENSION_SCALE",
        "()   2B  ascii(2)            NAME@           Y",
        "(1) 16B  {ref (object), u32} REFERENCE_LIST@ HDF5 error: 'dtype not supported: {ref (object), u32}'",
    ];
    assert_output_lines(output, expected_lines);
}

#[test]
fn cat() {
    let mut h5sh = launch_h5sh();

    send_command_no_output(&mut h5sh, "cat base/label-utf8");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = vec!["This is a UTF-8 dataset"];
    assert_output_lines(output, expected_lines);

    send_command_no_output(&mut h5sh, "cat base/long_array");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = vec!["[0, 1, 2, 3, 4, ..., 1025, 1026, 1027, 1028, 1029]"];
    assert_output_lines(output, expected_lines);
}

#[test]
fn find_location() {
    let mut h5sh = launch_h5sh();

    send_command_no_output(&mut h5sh, "find utf8");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = vec!["base/label-utf8"];
    assert_output_lines(output, expected_lines);

    send_command_no_output(&mut h5sh, "find empty");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = vec!["base/g_empty"];
    assert_output_lines(output, expected_lines);

    send_command_no_output(&mut h5sh, "find all_.*a");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = vec!["base/arrays/all_normal_f32", "base/booleans/all_false"];
    assert_output_lines(output, expected_lines);

    send_command_no_output(&mut h5sh, "find all_.*a base");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = vec!["arrays/all_normal_f32", "booleans/all_false"];
    assert_output_lines(output, expected_lines);
}

#[test]
fn find_attr() {
    let mut h5sh = launch_h5sh();

    send_command_no_output(&mut h5sh, "find @testo");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = vec![
        "base/label-utf8",
        "  testo1 = test attribute 1",
        "  testo2 = another attribute",
        "base/sub-group/nested_ds",
        "  testo = nested ds",
    ];
    assert_output_lines(output, expected_lines);

    send_command_no_output(&mut h5sh, "find @test=other");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = vec!["base/label-utf8", "  testo2 = another attribute"];
    assert_output_lines(output, expected_lines);
}

#[test]
fn inspect_dataset_int() {
    let mut h5sh = launch_h5sh();

    send_command_no_output(&mut h5sh, "inspect base/arrays/ints");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = [
        "Dataset",
        "DType: i64",
        "Shape: [4]  Volume: 4  Size: 32B",
        "Range: [-28, 8]  Mean: -6.5",
        "Zeros: 1",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }
}

#[test]
fn inspect_dataset_float() {
    let mut h5sh = launch_h5sh();

    send_command_no_output(&mut h5sh, "inspect base/arrays/all_normal_f32");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = [
        "Dataset",
        "DType: f32",
        "Shape: [3]  Volume: 3  Size: 12B",
        "Range: [-0.2, 10.5]  Mean: 4.913333351413409",
        "Zeros: 0  NaNs: 0  Infs: 0",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }

    send_command_no_output(&mut h5sh, "inspect base/arrays/some_nan_inf");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = [
        "Dataset",
        "DType: f64",
        "Shape: [3, 2]  Volume: 6  Size: 48B",
        "Range: [1.0, 4.1]  Mean: 2.4",
        "Zeros: 0  NaNs: 1  Infs: 2",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }

    send_command_no_output(&mut h5sh, "inspect base/arrays/all_inf");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = [
        "Dataset",
        "DType: f64",
        "Shape: [3]  Volume: 3  Size: 24B",
        "Range: [-inf, inf]  Mean: -inf",
        "Zeros: 0  NaNs: 0  Infs: 3",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }
}

#[test]
fn inspect_dataset_boolean() {
    let mut h5sh = launch_h5sh();

    send_command_no_output(&mut h5sh, "inspect base/booleans/all_true");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = [
        "Dataset",
        "DType: bool",
        "Shape: [3]  Volume: 3  Size: 3B",
        "All true: true  Any true: true",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }

    send_command_no_output(&mut h5sh, "inspect base/booleans/all_false");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = [
        "Dataset",
        "DType: bool",
        "Shape: [4]  Volume: 4  Size: 4B",
        "All true: false  Any true: false",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }

    send_command_no_output(&mut h5sh, "inspect base/booleans/mixed");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = [
        "Dataset",
        "DType: bool",
        "Shape: [5]  Volume: 5  Size: 5B",
        "All true: false  Any true: true",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }
}

#[test]
fn inspect_dataset_ascii_fixed_len() {
    let mut h5sh = launch_h5sh();

    send_command_no_output(&mut h5sh, "inspect base/short");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = [
        "Dataset",
        "DType: ascii(6)",
        "Shape: []  Volume: 1",
        "All ASCII: true",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }
}

#[test]
fn inspect_dataset_utf8_var_length() {
    let mut h5sh = launch_h5sh();

    send_command_no_output(&mut h5sh, "inspect base/label-utf8");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = [
        "Dataset",
        "DType: utf-8",
        "Shape: []  Volume: 1",
        "All ASCII: true",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }
}

#[test]
fn inspect_dataset_reference() {
    let mut h5sh = launch_h5sh();

    send_command_no_output(&mut h5sh, "inspect base/multi_ref");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = ["Dataset", "DType: ref (object)", "Shape: [3]  Volume: 3"];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }
}

#[test]
fn inspect_attr_int() {
    let mut h5sh = launch_h5sh();

    send_command_no_output(&mut h5sh, "inspect base/sub-group@array");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = [
        "Attribute",
        "DType: i64",
        "Shape: [4]  Volume: 4  Size: 32B",
        "Range: [1, 6]  Mean: 3.5",
        "Zeros: 0",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }

    send_command_no_output(&mut h5sh, "inspect base/arrays/some_nan_inf");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = [
        "Dataset",
        "DType: f64",
        "Shape: [3, 2]  Volume: 6  Size: 48B",
        "Range: [1.0, 4.1]  Mean: 2.4",
        "Zeros: 0  NaNs: 1  Infs: 2",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }

    send_command_no_output(&mut h5sh, "inspect base/arrays/all_inf");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = [
        "Dataset",
        "DType: f64",
        "Shape: [3]  Volume: 3  Size: 24B",
        "Range: [-inf, inf]  Mean: -inf",
        "Zeros: 0  NaNs: 0  Infs: 3",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }
}

#[test]
fn inspect_group() {
    let mut h5sh = launch_h5sh();

    send_command_no_output(&mut h5sh, "inspect base/");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = [
        "Group/",
        "Groups: 4  Datasets: 5",
        "Named datatypes: 0  Type maps: 0",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }
}

#[test]
fn batch_ls() {
    let output = launch_h5sh_in_batch_mode("ls");
    assert!(output.status.success());
    let output = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output, "bad_refs/  base/  dim_scales/\n");

    let output = launch_h5sh_in_batch_mode("ls -l base");
    assert!(output.status.success());
    let output = String::from_utf8_lossy(&output.stdout);

    let expected_lines = [
        "            grp          arrays/",
        "            grp          booleans/",
        "            grp          g_empty/",
        "()     16B  utf-8        label-utf8 This is a UTF-8 dataset",
        "(1030)  8Ki f64          long_array [0, 1, 2, 3, 4, 5, 6, 7 ...",
        "(3)    24B  ref (object) multi_ref  [/base/label-utf8, /base/booleans, /b ...",
        "()      6B  ascii(6)     short      shorty",
        "()      8B  ref (object) single_ref /base/arrays/all_normal_f32",
        "            grp          sub-group/",
    ];
    for (actual, expected) in output.lines().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }
}

#[test]
fn initial_commands() {
    let mut h5sh = launch_h5sh_with_args(&["-i cd base"]);

    send_command_no_output(&mut h5sh, "pwd");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = ["/base"];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }

    send_command_no_output(&mut h5sh, "ls");
    let output = read_all_lines(&mut h5sh);
    let expected_lines = vec![
        "arrays/    g_empty/    long_array  short       sub-group/",
        "booleans/  label-utf8  multi_ref   single_ref",
    ];
    for (actual, expected) in output.iter().zip(expected_lines.iter()) {
        assert!(
            actual.starts_with(expected),
            "Expected '{actual}' to  start with '{expected}'"
        );
    }
}

#[test]
fn help() {
    let mut h5sh = launch_h5sh();
    send_command_no_output(&mut h5sh, "help");
    let output = read_all_lines(&mut h5sh);
    // `help` lists a command:
    assert!(output.iter().filter(|line| line.contains("ls")).count() > 0);
    // `help` lists an alias:
    assert!(output.iter().filter(|line| line.contains("..")).count() > 0);
}

#[test]
fn file_doesnt_exist() -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(exe_path())
        .arg("test/file/does_not/exist")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?
        .wait_with_output()?;

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Failed to open file"));
    assert!(stderr.contains("No such file or directory"));

    Ok(())
}

#[test]
fn file_doesnt_exist_open_cmd() -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(exe_path())
        .arg("open")
        .arg("test/file/does_not/exist")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?
        .wait_with_output()?;

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Failed to open file"));
    assert!(stderr.contains("No such file or directory"));

    Ok(())
}

#[test]
fn self_cmd_help() -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(exe_path())
        .arg("self")
        .arg("help")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?
        .wait_with_output()?;

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Manage the h5sh executable"));

    Ok(())
}
