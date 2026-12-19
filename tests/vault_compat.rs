// Build the oracle inside this module so Go permits imports of internal/*.
// No test-only production crypto settings or edits to the Go tree.
use std::{fs, process::Command};
use toolbench::{
    auth2fa,
    vault::{Manager, Note},
};
#[test]
fn go_and_rust_read_each_others_vaults() {
    let go = std::env::var_os("GO").unwrap_or_else(|| "go".into());
    if Command::new(&go).arg("version").output().is_err() {
        eprintln!("Go not installed, skipping Go interoperability test");
        return;
    }
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let source = dir.path().join("oracle.go");
    fs::write(&source,r#"package main
import (
 "os"
 "github.com/omimibot/toolbench/internal/vault"
 "github.com/omimibot/toolbench/internal/auth2fa"
)
func check(e error) { if e!=nil { panic(e) } }
func main(){
 v,e:=vault.New(os.Args[2]);check(e);defer v.Close()
 if os.Args[1]=="create" {check(v.Init("password"))}
 t,e:=v.Unlock("password");check(e)
 if os.Args[1]=="create" {
  a,e:=auth2fa.Parse("otpauth://hotp/X:test?secret=MZXW6&counter=41");check(e)
  check(v.Add(t,[]auth2fa.Account{a}))
  _,e=v.EditNote(t,vault.Note{Title:"private",Tags:[]string{"tag"},Body:"hello 世界"},false);check(e)
 } else {
  _,list,e:=v.Codes(t);check(e)
  if len(list)!=1 || list[0].Counter!=41 || list[0].Name!="test" {panic("account")}
  uri,e:=v.URI(t,list[0].ID);check(e)
  if uri!="otpauth://hotp/X:test?counter=41&issuer=X&secret=MZXW6" {panic("secret")}
  notes,e:=v.Notes(t);check(e)
  if os.Args[1]=="legacy" {if len(notes)!=0 {panic("legacy")};return}
  if len(notes)!=1 || notes[0].Body!="hello 世界" || notes[0].Tags[0]!="tag" {panic("notes")}
 }
}
"#).unwrap();
    let exe = dir.path().join("oracle.exe");
    assert!(Command::new(go)
        .arg("build")
        .arg("-o")
        .arg(&exe)
        .arg(source)
        .status()
        .unwrap()
        .success());
    let run = |mode: &str, name: &str| {
        assert!(Command::new(&exe)
            .arg(mode)
            .arg(dir.path().join(name))
            .status()
            .unwrap()
            .success())
    };
    run("create", "go.json");
    let mut v = Manager::new(dir.path().join("go.json")).unwrap();
    let t = v.unlock("password").unwrap();
    let codes = v.codes(&t).unwrap();
    assert_eq!(codes["accounts"][0]["counter"], "41");
    assert_eq!(
        v.uri(&t, codes["accounts"][0]["id"].as_str().unwrap())
            .unwrap(),
        "otpauth://hotp/X:test?counter=41&issuer=X&secret=MZXW6"
    );
    assert_eq!(v.notes(&t).unwrap()[0].body, "hello 世界");
    let mut v = Manager::new(dir.path().join("rust.json")).unwrap();
    v.init("password").unwrap();
    let t = v.unlock("password").unwrap();
    v.add(
        &t,
        auth2fa::preview("otpauth://hotp/X:test?secret=MZXW6&counter=41").unwrap(),
    )
    .unwrap();
    run("legacy", "rust.json");
    v.edit_note(
        &t,
        Note {
            id: String::new(),
            title: "private".into(),
            body: "hello 世界".into(),
            tags: vec!["tag".into()],
            updated_at: String::new(),
        },
        false,
    )
    .unwrap();
    v.close();
    run("read", "rust.json");
}
