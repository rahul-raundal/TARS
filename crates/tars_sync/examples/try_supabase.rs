//! Tries what sync would need in a real Supabase project, with made-up data. It
//! never opens the notes of Tars.
//!
//! ```powershell
//! cargo run -p tars_sync --example try_supabase -- connect
//! cargo run -p tars_sync --example try_supabase -- run
//! cargo run -p tars_sync --example try_supabase -- check
//! cargo run -p tars_sync --example try_supabase -- forget
//! ```
//!
//! - `connect` asks for the address and a secret key, and puts them into the
//!   credential store of Windows. The key isn't shown while it is typed.
//! - `run` tries everything and says what works.
//! - `check` asks for changes once and adds a line to a log. Run each day, it
//!   shows if that keeps a free project from being paused.
//! - `forget` deletes what `run` made in the project, and the stored key.
//!
//! With `--local` as well, it talks to a pretend project on this computer.

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    experiment::main()
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod experiment {
    use std::{
        io::{BufRead as _, Write as _},
        path::Path,
        time::Instant,
    };

    use anyhow::{Context as _, Result, bail, ensure};
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use serde_json::{Value, json};
    use tars_sync::{Answer, Client, Method, Request, SecretKey};
    use tars_system::{delete_secret, read_secret, save_secret};
    use uuid::Uuid;
    use windows::{
        ApplicationModel::Package,
        Win32::System::Console::{
            CONSOLE_MODE, ENABLE_ECHO_INPUT, GetConsoleMode, GetStdHandle, STD_INPUT_HANDLE,
            SetConsoleMode,
        },
    };
    use zeroize::Zeroizing;

    const NAME: &str = "Tars";
    const BUCKET: &str = "tars-experiment";
    const FORMAT: i32 = 1;
    /// Marks a space as ours, so that `forget` never deletes a real one.
    const MARK: &str = "experiment";

    pub(crate) fn main() -> Result<()> {
        let words: Vec<String> = std::env::args().skip(1).collect();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let (command, is_local) = match words.as_slice() {
            [command] => (*command, false),
            [command, "--local"] => (*command, true),
            _ => ("", false),
        };
        match command {
            "connect" => connect(is_local),
            "run" => run(is_local),
            "check" => check(is_local),
            "forget" => forget(is_local),
            _ => bail!("say one of: connect, run, check, forget"),
        }
    }

    #[expect(clippy::print_stdout, reason = "the result is for the terminal")]
    fn say(text: impl std::fmt::Display) {
        println!("{text}");
    }

    fn secret_name(is_local: bool) -> &'static str {
        if is_local {
            "Tars/sync-experiment-local"
        } else {
            "Tars/sync-experiment"
        }
    }

    fn connect(is_local: bool) -> Result<()> {
        say("Address of the project, such as https://abcdef.supabase.co:");
        let address = line()?;
        let address = address.trim();
        let is_expected = if is_local {
            address.starts_with("http://127.0.0.1:")
        } else {
            address.trim_end_matches('/').ends_with(".supabase.co")
        };
        ensure!(is_expected, "this is not the address of a project");
        say("Secret key. It starts with sb_secret_, and nothing is shown while you paste it:");
        let key = if is_local { line()? } else { hidden_line()? };
        let key = key.trim();
        ensure!(
            key.starts_with("sb_secret_"),
            "this is not a secret key. Nothing was saved"
        );
        // Says early if one of them can't be right.
        open(address, key)?;
        let both = Zeroizing::new(format!("{address}\n{key}"));
        save_secret(secret_name(is_local), both.as_bytes())?;
        say("Saved in the credential store of Windows.");
        say_where();
        Ok(())
    }

    fn line() -> Result<Zeroizing<String>> {
        let mut line = Zeroizing::new(String::new());
        std::io::stdin().lock().read_line(&mut line)?;
        Ok(line)
    }

    #[expect(unsafe_code, reason = "Windows has no safe interface for this")]
    fn hidden_line() -> Result<Zeroizing<String>> {
        let mut mode = CONSOLE_MODE::default();
        // SAFETY: the handle belongs to the process, and `mode` outlives the call.
        let input = unsafe {
            let input = GetStdHandle(STD_INPUT_HANDLE)?;
            GetConsoleMode(input, &raw mut mode)
                .context("the key must be typed into a terminal window")?;
            SetConsoleMode(input, mode & !ENABLE_ECHO_INPUT)?;
            input
        };
        let line = line();
        // SAFETY: as above.
        unsafe { SetConsoleMode(input, mode) }?;
        line
    }

    /// A program inside an app package may see a credential store of its own.
    fn say_where() {
        say(if Package::Current().is_ok() {
            "This ran INSIDE an app package, so it says nothing about the real app."
        } else {
            "This ran outside of any app package, as the real app does."
        });
    }

    fn open(address: &str, key: &str) -> Result<Client> {
        let key = SecretKey::new(Zeroizing::new(key.to_owned()))?;
        Ok(Client::new(address, &key, NAME)?)
    }

    fn stored(is_local: bool) -> Result<Zeroizing<String>> {
        let both = read_secret(secret_name(is_local))?.context("run `connect` first")?;
        Ok(Zeroizing::new(
            std::str::from_utf8(&both)
                .context("the stored key is damaged")?
                .to_owned(),
        ))
    }

    fn split(both: &str) -> Result<(&str, &str)> {
        both.split_once('\n').context("the stored key is damaged")
    }

    /// The data is made up, so the whole reason may be shown.
    fn good(answer: Answer) -> Result<Answer> {
        ensure!(
            answer.is_success(),
            "refused with {}: {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        Ok(answer)
    }

    fn rest(client: &Client, method: Method, path: &str, body: Option<&Value>) -> Result<Value> {
        let body = body.map(Value::to_string);
        let answer = good(
            client.send(Request {
                method,
                path: &format!("/rest/v1/{path}"),
                headers: &[("Prefer", "return=representation")],
                body: body
                    .as_ref()
                    .map(|body| ("application/json", body.as_bytes())),
            })?,
        )?;
        Ok(serde_json::from_slice(&answer.body)?)
    }

    fn call(client: &Client, name: &str, body: &Value) -> Result<Value> {
        rest(client, Method::Post, &format!("rpc/{name}"), Some(body))
    }

    /// The space of an earlier run, if there is one.
    fn space(client: &Client) -> Result<Option<Uuid>> {
        let rows = rest(
            client,
            Method::Get,
            "tars_space?select=space_id,key_box",
            None,
        )?;
        let Some(row) = rows.get(0) else {
            return Ok(None);
        };
        ensure!(
            row["key_box"][MARK] == true,
            "this project already holds real notes. Use another one"
        );
        let id = row["space_id"].as_str().context("the space has no ID")?;
        Ok(Some(id.parse()?))
    }

    struct Trial {
        client: Client,
        space: Uuid,
        device: Uuid,
        seen: i64,
    }

    impl Trial {
        fn pull(&self, after: i64) -> Result<Value> {
            call(
                &self.client,
                "tars_pull",
                &json!({"p_space": self.space, "p_device": self.device, "p_after": after}),
            )
        }

        fn push(&self, base: i64, change: Uuid, items: &[(String, Vec<u8>)]) -> Result<Value> {
            let items: Vec<Value> = items
                .iter()
                .map(|(name, data)| json!({"name": name, "data": STANDARD.encode(data)}))
                .collect();
            call(
                &self.client,
                "tars_push",
                &json!({
                    "p_space": self.space, "p_device": self.device, "p_format": FORMAT,
                    "p_base": base, "p_change": change, "p_items": items,
                }),
            )
        }
    }

    fn run(is_local: bool) -> Result<()> {
        say_where();
        let both = stored(is_local)?;
        let (address, key) = split(&both)?;
        let client = open(address, key)?;
        let mut failed = 0;
        let mut note = |name: &str, result: Result<String>| match result {
            Ok(detail) => say(format!("  works   {name}: {detail}")),
            Err(error) => {
                failed += 1;
                say(format!("  FAILED  {name}: {error:#}"));
            }
        };

        note("script", script(&client));
        let space = match make_space(&client) {
            Ok(space) => space,
            Err(error) => {
                note("space", Err(error));
                bail!("nothing else can be tried without a space");
            }
        };
        note("change only from the expected value", swap(&client, space));
        let mut trial = Trial {
            client,
            space,
            device: Uuid::new_v4(),
            seen: 0,
        };
        note("send, fetch and refuse", exchange(&mut trial));
        note("1 MB at once", large(&mut trial));
        note("nothing new", nothing_new(&trial));
        note("files", files(&trial.client));
        note("wrong key", wrong_key(address));
        say(format!("  asked   {}", browser(address, key)?));
        ensure!(failed == 0, "{failed} did not work");
        say("Everything works. `forget` deletes what this made.");
        Ok(())
    }

    fn script(client: &Client) -> Result<String> {
        let version = call(client, "tars_script", &json!({}))
            .context("was setup.sql run in the SQL editor?")?;
        ensure!(version == 1, "version {version} instead of 1");
        Ok("version 1".into())
    }

    fn make_space(client: &Client) -> Result<Uuid> {
        if let Some(space) = space(client)? {
            return Ok(space);
        }
        let id = Uuid::new_v4();
        let row = json!({"space_id": id, "format": FORMAT, "key_box": {MARK: true}});
        rest(client, Method::Post, "tars_space", Some(&row))?;
        Ok(id)
    }

    fn swap(client: &Client, space: Uuid) -> Result<String> {
        let change = json!({"format": FORMAT});
        let path = |old: i32| format!("tars_space?space_id=eq.{space}&format=eq.{old}");
        let changed = rest(client, Method::Patch, &path(FORMAT), Some(&change))?;
        let refused = rest(client, Method::Patch, &path(99), Some(&change))?;
        ensure!(
            changed.as_array().map(Vec::len) == Some(1),
            "the right value was refused"
        );
        ensure!(refused == json!([]), "a wrong value was accepted");
        Ok("yes".into())
    }

    fn exchange(trial: &mut Trial) -> Result<String> {
        let head = trial.pull(0)?["head"].as_i64().context("no head")?;
        let (name, data) = (Uuid::new_v4().to_string(), vec![0, 1, 2, 0xff]);
        let change = Uuid::new_v4();
        let items = [(name.clone(), data.clone())];
        let saved = trial.push(head, change, &items)?;
        ensure!(
            saved == json!({"result": "saved", "head": head + 1}),
            "sending gave {saved}"
        );
        let pulled = trial.pull(head)?;
        ensure!(
            pulled["items"]
                == json!([{"name": name, "seq": head + 1, "data": STANDARD.encode(data)}]),
            "fetching gave {pulled}"
        );
        ensure!(
            pulled["last_push"]["change"] == json!(change),
            "the last push was forgotten"
        );
        let late = trial.push(head, Uuid::new_v4(), &items)?;
        ensure!(
            late == json!({"result": "behind", "head": head + 1}),
            "a late sender got {late}"
        );
        trial.seen = head + 1;
        Ok("a late sender was refused".into())
    }

    fn large(trial: &mut Trial) -> Result<String> {
        let mut items = Vec::new();
        for _ in 0..100 {
            let mut data = vec![0; 10 * 1024];
            getrandom::fill(&mut data)?;
            items.push((Uuid::new_v4().to_string(), data));
        }
        let start = Instant::now();
        let saved = trial.push(trial.seen, Uuid::new_v4(), &items)?;
        let sent = start.elapsed();
        ensure!(saved["result"] == "saved", "sending gave {saved}");
        let start = Instant::now();
        let pulled = trial.pull(trial.seen)?;
        let fetched = start.elapsed();
        let count = pulled["items"].as_array().map_or(0, Vec::len);
        ensure!(count == items.len(), "{count} objects came back");
        for (item, (name, data)) in pulled["items"].as_array().into_iter().flatten().zip(&items) {
            ensure!(
                item["name"] == json!(name) && item["data"] == json!(STANDARD.encode(data)),
                "an object came back changed"
            );
        }
        trial.seen = saved["head"].as_i64().context("no head")?;
        Ok(format!("sent in {sent:.1?}, fetched in {fetched:.1?}"))
    }

    fn nothing_new(trial: &Trial) -> Result<String> {
        let start = Instant::now();
        let pulled = trial.pull(trial.seen)?;
        ensure!(pulled["items"] == json!([]), "there was something");
        Ok(format!(
            "{} bytes in {:.1?}",
            pulled.to_string().len(),
            start.elapsed()
        ))
    }

    /// The design needs the same key to work for files, which the documentation
    /// of Supabase doesn't say.
    fn files(client: &Client) -> Result<String> {
        let bucket = json!({"id": BUCKET, "name": BUCKET, "public": false}).to_string();
        let made = client.send(Request {
            method: Method::Post,
            path: "/storage/v1/bucket",
            headers: &[],
            body: Some(("application/json", bucket.as_bytes())),
        })?;
        // From an earlier run that stopped halfway.
        let is_there = String::from_utf8_lossy(&made.body).contains("already exists");
        if !is_there {
            good(made).context("making a bucket")?;
        }
        let name = Uuid::new_v4().to_string();
        let mut data = vec![0; 1024 * 1024];
        getrandom::fill(&mut data)?;
        good(client.send(Request {
            method: Method::Post,
            path: &format!("/storage/v1/object/{BUCKET}/{name}"),
            headers: &[],
            body: Some(("application/octet-stream", &data)),
        })?)
        .context("sending a file")?;
        let get = |path: &str| {
            client.send(Request {
                method: Method::Get,
                path,
                headers: &[],
                body: None,
            })
        };
        let fetched = good(get(&format!(
            "/storage/v1/object/authenticated/{BUCKET}/{name}"
        ))?)
        .context("fetching a file")?;
        ensure!(fetched.body == data, "the file came back changed");
        let public = get(&format!("/storage/v1/object/public/{BUCKET}/{name}"))?;
        ensure!(!public.is_success(), "the file is public");
        delete_bucket(client)?;
        Ok("made, sent, fetched, not public, deleted".into())
    }

    /// Names the files one by one, because Supabase may empty a bucket later.
    fn delete_bucket(client: &Client) -> Result<()> {
        let send = |method, path: &str, body: &Value| {
            client.send(Request {
                method,
                path,
                headers: &[],
                body: Some(("application/json", body.to_string().as_bytes())),
            })
        };
        let is_missing = |answer: &Answer| {
            String::from_utf8_lossy(&answer.body)
                .to_lowercase()
                .contains("not found")
        };
        let all = json!({"prefix": "", "limit": 1000});
        let list = send(
            Method::Post,
            &format!("/storage/v1/object/list/{BUCKET}"),
            &all,
        )?;
        if is_missing(&list) {
            return Ok(());
        }
        let list: Value = serde_json::from_slice(&good(list).context("listing files")?.body)?;
        let names: Vec<&str> = list
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|file| file["name"].as_str())
            .collect();
        if !names.is_empty() {
            let path = format!("/storage/v1/object/{BUCKET}");
            good(send(Method::Delete, &path, &json!({"prefixes": names}))?)
                .context("deleting files")?;
        }
        let gone = client.send(Request {
            method: Method::Delete,
            path: &format!("/storage/v1/bucket/{BUCKET}"),
            headers: &[],
            body: None,
        })?;
        if !is_missing(&gone) {
            good(gone).context("deleting the bucket")?;
        }
        Ok(())
    }

    const ASK: Request<'_> = Request {
        method: Method::Post,
        path: "/rest/v1/rpc/tars_script",
        headers: &[],
        body: Some(("application/json", b"{}")),
    };

    fn wrong_key(address: &str) -> Result<String> {
        let answer = open(address, "sb_secret_wrong")?.send(ASK)?;
        ensure!(answer.status == 401, "{} instead of 401", answer.status);
        Ok("refused with 401".into())
    }

    /// `tars_media` calls itself this.
    fn browser(address: &str, key: &str) -> Result<String> {
        let key = SecretKey::new(Zeroizing::new(key.to_owned()))?;
        let client = Client::new(address, &key, "Mozilla/5.0 (compatible; Tars)")?;
        let status = client.send(ASK)?.status;
        Ok(format!("a name like a browser's gets {status}"))
    }

    fn check(is_local: bool) -> Result<()> {
        say_where();
        let both = stored(is_local)?;
        let (address, key) = split(&both)?;
        let result = open(address, key).and_then(|client| {
            let space = space(&client)?.context("use `run` first")?;
            let body = json!({"p_space": space, "p_device": Uuid::nil(), "p_after": 0});
            call(&client, "tars_pull", &body)
        });
        let word = match &result {
            Ok(_) => "awake".to_owned(),
            Err(error) => format!("{error:#}").replace(['\r', '\n'], " "),
        };
        // The pretend project must not look like an answer of the real one.
        let name = if is_local {
            "sync-experiment-local.log"
        } else {
            "sync-experiment.log"
        };
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .join(name);
        let mut log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        writeln!(log, "{} {word}", jiff::Timestamp::now())?;
        result?;
        say(format!(
            "The project is awake. A line was added to target/{name}."
        ));
        Ok(())
    }

    /// The key goes in any case, also if the project is paused or gone.
    fn forget(is_local: bool) -> Result<()> {
        let both = stored(is_local)?;
        let cleaned = clean(&both);
        delete_secret(secret_name(is_local))?;
        say("Deleted the key from this computer. It works until you delete it in Supabase.");
        cleaned.context("the made-up data is still in the project")?;
        say("Deleted the made-up data in the project.");
        Ok(())
    }

    fn clean(both: &str) -> Result<()> {
        let (address, key) = split(both)?;
        let client = open(address, key)?;
        if let Some(space) = space(&client)? {
            rest(&client, Method::Delete, "tars_objects?seq=gt.0", None)?;
            rest(&client, Method::Delete, "tars_devices?seq=gte.0", None)?;
            let path = format!("tars_space?space_id=eq.{space}");
            rest(&client, Method::Delete, &path, None)?;
        }
        delete_bucket(&client)
    }
}
