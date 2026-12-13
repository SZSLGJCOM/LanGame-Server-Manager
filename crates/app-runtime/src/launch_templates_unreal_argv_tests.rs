use super::*;

#[test]
fn bellwright_and_icarus_keep_delimiters_inside_the_native_value() {
    for (exe, keys) in [
        (
            "BellwrightServer-Win64-Shipping.exe",
            &["-ServerName", "-SaveFile", "-UserDir", "-ModsDir"][..],
        ),
        (
            "IcarusServer-Win64-Shipping.exe",
            &["-SteamServerName", "-UserDir"][..],
        ),
    ] {
        let executable = Path::new(exe);
        for key in keys {
            for value in ["Village,01", "Village)02", r"data\试验,03"] {
                let args = vec![format!("{key}={value}"), "-Port=7850".to_string()];
                let expected = format!(r#"{exe} "{key}=\"{value}\"" -Port=7850"#);
                assert_eq!(build_command_line(executable, &args), expected);
                assert_eq!(crate::build_spawn_command_line(exe, &args), expected);
            }
        }
    }
}

#[test]
fn unreal_argv_quoting_preserves_native_space_handling_and_other_options() {
    let executable = Path::new("server/BELLWRIGHTSERVER-Win64-Shipping.EXE");
    assert_eq!(
        quote_launch_argument(executable, "-UserDir=data folder,02"),
        r#""-UserDir=data folder,02""#
    );
    assert_eq!(
        quote_launch_argument(executable, "-savefile=plain"),
        "-savefile=plain"
    );
    assert_eq!(
        quote_launch_argument(executable, "-savefile=Village,01"),
        r#""-savefile=\"Village,01\"""#
    );
    for (exe, arg) in [
        ("BellwrightServer-Win64-Shipping.exe", "-LogCmds=A,B"),
        ("IcarusServer-Win64-Shipping.exe", "-SaveFile=Village,01"),
        ("OtherServer.exe", "-UserDir=data,01"),
    ] {
        assert_eq!(quote_launch_argument(Path::new(exe), arg), arg);
    }
}
