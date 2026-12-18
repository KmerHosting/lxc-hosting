//! Framework detection (SPEC "Detection", in order): Dockerfile, package.json frameworks, deno,
//! Python, PHP, Go, Rust, Ruby, Java, .NET, static index.html. The input is the file list of the
//! project root and the text of a few key files; the output is how to install, build and start it,
//! or a failure with a code, a message and a fix hint. Also detects the databases a project uses.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::InstantError;

/// Runtime versions of the build image (Alpine 3.22).
pub const NODE_MAJOR: u32 = 22;
pub const PYTHON_MINOR: u32 = 12;

/// What the engine reads from a project: relative file paths (without node_modules, .git, vendor)
/// and the text of the key files it asked for.
#[derive(Debug, Default, Clone)]
pub struct Tree {
    pub files: Vec<String>,
    pub contents: HashMap<String, String>,
}

impl Tree {
    pub fn has(&self, path: &str) -> bool {
        self.files.iter().any(|f| f == path)
    }
    pub fn text(&self, path: &str) -> Option<&str> {
        self.contents.get(path).map(String::as_str)
    }
    pub fn any_ext(&self, ext: &str) -> Option<&String> {
        self.files.iter().filter(|f| !f.contains('/')).find(|f| f.ends_with(ext))
    }
    /// Key files the detector reads, among the files present.
    pub fn wanted(files: &[String]) -> Vec<String> {
        const NAMES: &[&str] = &[
            "package.json",
            "deno.json",
            "deno.jsonc",
            "requirements.txt",
            "pyproject.toml",
            "Pipfile",
            "composer.json",
            "go.mod",
            "Cargo.toml",
            "Gemfile",
            "pom.xml",
            "build.gradle",
            "build.gradle.kts",
            "Dockerfile",
            ".env.example",
            ".env.sample",
            ".env",
            "prisma/schema.prisma",
            "manage.py",
            "app.py",
            "main.py",
            "wsgi.py",
            "server.py",
            "application.py",
            "asgi.py",
            "streamlit_app.py",
            "svelte.config.js",
            "svelte.config.ts",
            "astro.config.mjs",
            "astro.config.ts",
            "astro.config.js",
            "wp-config.php",
            "wp-config-sample.php",
            "config/database.php",
            "config.ru",
            ".python-version",
            ".nvmrc",
            "app.rb",
            "angular.json",
        ];
        files
            .iter()
            .filter(|f| {
                NAMES.contains(&f.as_str()) || (f.ends_with(".csproj") && !f.contains('/')) || (f.ends_with("/settings.py") && f.matches('/').count() == 1)
            })
            .cloned()
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Serve {
    /// Static files served by nginx inside the run container; `spa` falls back to index.html.
    Static { dir: String, spa: bool },
    /// A process that listens on $PORT.
    Process { start: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub framework: String,
    pub runtime: String,
    /// Alpine packages for the runtime.
    pub packages: Vec<String>,
    pub install: Option<String>,
    pub build: Option<String>,
    pub serve: Serve,
    pub port: u16,
    /// Extra environment for build and run (e.g. NODE_ENV).
    pub env: Vec<(String, String)>,
    pub databases: Vec<String>,
}

impl Plan {
    pub fn to_json(&self) -> Value {
        let (start, output) = match &self.serve {
            Serve::Static { dir, spa } => (Value::Null, json!({ "dir": dir, "spa": spa })),
            Serve::Process { start } => (json!(start), Value::Null),
        };
        json!({
            "framework": self.framework, "runtime": self.runtime, "install": self.install, "build": self.build,
            "start": start, "static": output, "port": self.port, "databases": self.databases,
        })
    }
}

fn fail(code: &'static str, message: impl Into<String>, hint: impl Into<String>) -> InstantError {
    InstantError::new(422, code, message, hint)
}

pub fn no_entrypoint(candidates: &[String]) -> InstantError {
    if candidates.is_empty() {
        fail(
            "NO_ENTRYPOINT",
            "We could not find what to run in this project.",
            "Add a package.json, requirements.txt, composer.json, go.mod or an index.html at the root of the archive (not inside an extra folder).",
        )
    } else {
        fail(
            "MONOREPO_ROOT_REQUIRED",
            format!("This looks like a monorepo: projects were found in {}.", candidates.join(", ")),
            "Choose the folder to deploy (Root directory) in the project settings.",
        )
    }
}

fn pkg_deps(pkg: &Value) -> Vec<String> {
    let mut deps = Vec::new();
    for key in ["dependencies", "devDependencies"] {
        if let Some(obj) = pkg.get(key).and_then(Value::as_object) {
            deps.extend(obj.keys().cloned());
        }
    }
    deps
}

fn script<'a>(pkg: &'a Value, name: &str) -> Option<&'a str> {
    pkg.get("scripts").and_then(|s| s.get(name)).and_then(Value::as_str)
}

/// Major version a version range asks for, when it asks for more than we have.
fn too_new(range: &str, have: u32) -> Option<u32> {
    let digits: String = range.trim().trim_start_matches(['>', '=', '^', '~', 'v', ' ']).chars().take_while(|c| c.is_ascii_digit()).collect();
    let want: u32 = digits.parse().ok()?;
    (want > have).then_some(want)
}

struct Pm {
    install: &'static str,
    run: &'static str,
}

fn package_manager(tree: &Tree, root: &str) -> Pm {
    let at = |f: &str| tree.has(&join(root, f));
    if at("pnpm-lock.yaml") {
        Pm { install: "corepack enable && (pnpm install --frozen-lockfile || pnpm install)", run: "pnpm run" }
    } else if at("yarn.lock") {
        Pm { install: "corepack enable && yarn install", run: "yarn run" }
    } else if at("bun.lockb") || at("bun.lock") {
        Pm { install: "npm install -g bun && bun install", run: "bun run" }
    } else if at("package-lock.json") {
        Pm { install: "npm ci --no-audit --no-fund || npm install --no-audit --no-fund", run: "npm run" }
    } else {
        Pm { install: "npm install --no-audit --no-fund", run: "npm run" }
    }
}

fn join(root: &str, f: &str) -> String {
    if root.is_empty() { f.to_string() } else { format!("{root}/{f}") }
}

fn node_plan(framework: &str, pm: &Pm, build: Option<String>, serve: Serve) -> Plan {
    Plan {
        framework: framework.into(),
        runtime: format!("node{NODE_MAJOR}"),
        packages: vec!["nodejs".into(), "npm".into(), "libc6-compat".into(), "gcompat".into()],
        install: Some(pm.install.into()),
        build,
        serve,
        port: 3000,
        env: vec![("NODE_ENV".into(), "production".into()), ("NEXT_TELEMETRY_DISABLED".into(), "1".into())],
        databases: vec![],
    }
}

fn detect_node(tree: &Tree, pkg: &Value) -> Result<Plan, InstantError> {
    if let Some(range) = pkg.get("engines").and_then(|e| e.get("node")).and_then(Value::as_str)
        && let Some(want) = too_new(range, NODE_MAJOR)
    {
        return Err(fail(
            "UNSUPPORTED_RUNTIME_VERSION",
            format!("This project asks for Node.js {want} (engines.node = \"{range}\"); Instant Deploy runs Node.js {NODE_MAJOR}."),
            format!("Set \"engines\": {{\"node\": \">={NODE_MAJOR}\"}} in package.json if your code works on Node.js {NODE_MAJOR}."),
        ));
    }
    let deps = pkg_deps(pkg);
    let has = |d: &str| deps.iter().any(|x| x == d);
    let has_prefix = |p: &str| deps.iter().any(|x| x.starts_with(p));
    let pm = package_manager(tree, "");
    let run = |s: &str| format!("{} {s}", pm.run);
    let build = script(pkg, "build").map(|_| run("build"));
    let start_script = script(pkg, "start").map(|_| run("start"));
    if has("next") {
        let standalone_safe = "npx next start -H 0.0.0.0 -p $PORT".to_string();
        return Ok(node_plan("next", &pm, Some(build.unwrap_or_else(|| "npx next build".into())), Serve::Process { start: standalone_safe }));
    }
    if has("nuxt") || has("nuxt3") {
        return Ok(node_plan(
            "nuxt",
            &pm,
            Some(build.unwrap_or_else(|| "npx nuxt build".into())),
            Serve::Process { start: "node .output/server/index.mjs".into() },
        ));
    }
    if has("@sveltejs/kit") {
        let cfg = tree.text("svelte.config.js").or(tree.text("svelte.config.ts")).unwrap_or("");
        if has("@sveltejs/adapter-node") || cfg.contains("adapter-node") {
            return Ok(node_plan("sveltekit", &pm, build, Serve::Process { start: "node build".into() }));
        }
        if has("@sveltejs/adapter-static") || cfg.contains("adapter-static") {
            return Ok(node_plan("sveltekit", &pm, build, Serve::Static { dir: "build".into(), spa: true }));
        }
        return Err(fail(
            "UNSUPPORTED_ADAPTER",
            "This SvelteKit project has no Node or static adapter.",
            "Install @sveltejs/adapter-node (npm i -D @sveltejs/adapter-node) and use it in svelte.config.js, then deploy again.",
        ));
    }
    if has("astro") {
        let cfg = ["astro.config.mjs", "astro.config.ts", "astro.config.js"].iter().find_map(|f| tree.text(f)).unwrap_or("");
        if has("@astrojs/node") || cfg.contains("@astrojs/node") {
            return Ok(node_plan("astro", &pm, build, Serve::Process { start: "HOST=0.0.0.0 node dist/server/entry.mjs".into() }));
        }
        return Ok(node_plan("astro", &pm, Some(build.unwrap_or_else(|| "npx astro build".into())), Serve::Static { dir: "dist".into(), spa: false }));
    }
    if has_prefix("@remix-run/") || has("@react-router/serve") {
        let start = start_script.unwrap_or_else(|| "npx remix-serve build/index.js".into());
        return Ok(node_plan("remix", &pm, build, Serve::Process { start }));
    }
    if has("@angular/core") {
        let name = pkg.get("name").and_then(Value::as_str).unwrap_or("app");
        return Ok(node_plan("angular", &pm, Some(build.unwrap_or_else(|| "npx ng build".into())), Serve::Static { dir: format!("dist/{name}"), spa: true }));
    }
    if has("@nestjs/core") {
        let start = if script(pkg, "start:prod").is_some() { run("start:prod") } else { "node dist/main".into() };
        return Ok(node_plan("nestjs", &pm, build, Serve::Process { start }));
    }
    for server in ["express", "fastify", "hono", "koa", "@hapi/hapi"] {
        if has(server) {
            let start = start_script
                .clone()
                .or_else(|| pkg.get("main").and_then(Value::as_str).map(|m| format!("node {m}")))
                .or_else(|| ["server.js", "index.js", "app.js", "src/index.js", "src/server.js"].iter().find(|f| tree.has(f)).map(|f| format!("node {f}")));
            let Some(start) = start else {
                return Err(fail(
                    "NO_ENTRYPOINT",
                    format!("This {server} app has no start script."),
                    "Add \"start\": \"node server.js\" to the scripts of package.json.",
                ));
            };
            return Ok(node_plan(server.trim_start_matches("@hapi/"), &pm, build, Serve::Process { start }));
        }
    }
    if has("vite") || has("react-scripts") || has("@vue/cli-service") || has("parcel") {
        let framework = if has("react") {
            "vite-react"
        } else if has("vue") {
            "vite-vue"
        } else if has("svelte") {
            "vite-svelte"
        } else if has("solid-js") {
            "vite-solid"
        } else {
            "vite"
        };
        let (framework, dir) = if has("react-scripts") { ("create-react-app", "build") } else { (framework, "dist") };
        if build.is_none() {
            return Err(fail(
                "NO_BUILD_SCRIPT",
                "This front-end project has no build script.",
                "Add \"build\": \"vite build\" to the scripts of package.json.",
            ));
        }
        return Ok(node_plan(framework, &pm, build, Serve::Static { dir: dir.into(), spa: true }));
    }
    if let Some(start) = start_script {
        return Ok(node_plan("node", &pm, build, Serve::Process { start }));
    }
    if build.is_some() && tree.has("index.html") {
        return Ok(node_plan("node-static", &pm, build, Serve::Static { dir: "dist".into(), spa: true }));
    }
    Err(fail(
        "NO_ENTRYPOINT",
        "package.json has no start or build script.",
        "Add a \"start\" script (for a server) or a \"build\" script (for a static site) to package.json.",
    ))
}

fn python_plan(framework: &str, start: String, install: String) -> Plan {
    Plan {
        framework: framework.into(),
        runtime: format!("python3.{PYTHON_MINOR}"),
        packages: ["python3", "py3-pip", "py3-virtualenv", "build-base", "python3-dev", "libffi-dev", "postgresql-dev", "mariadb-dev"]
            .map(String::from)
            .to_vec(),
        install: Some(format!("python3 -m venv /app/.venv && . /app/.venv/bin/activate && pip install --no-cache-dir -U pip && {install}")),
        build: None,
        serve: Serve::Process { start: format!(". /app/.venv/bin/activate && {start}") },
        port: 8000,
        env: vec![("PYTHONUNBUFFERED".into(), "1".into())],
        databases: vec![],
    }
}

fn python_module_with(tree: &Tree, needle: &str) -> Option<String> {
    ["app.py", "main.py", "wsgi.py", "server.py", "application.py", "asgi.py"]
        .iter()
        .find(|f| tree.text(f).is_some_and(|t| t.contains(needle)))
        .map(|f| f.trim_end_matches(".py").to_string())
}

fn detect_python(tree: &Tree) -> Result<Plan, InstantError> {
    let req = tree.text("requirements.txt").unwrap_or("").to_lowercase();
    let pyproject = tree.text("pyproject.toml").unwrap_or("").to_lowercase();
    let pipfile = tree.text("Pipfile").unwrap_or("").to_lowercase();
    let all = format!("{req}\n{pyproject}\n{pipfile}");
    for range in [tree.text(".python-version").unwrap_or(""), pyproject.lines().find(|l| l.trim_start().starts_with("requires-python")).unwrap_or("")] {
        let v: String = range.chars().skip_while(|c| !c.is_ascii_digit()).collect();
        let mut parts = v.split(['.', ',', '"', ' ']).filter(|p| !p.is_empty());
        if let (Some("3"), Some(minor)) = (parts.next(), parts.next())
            && let Ok(minor) = minor.parse::<u32>()
            && minor > PYTHON_MINOR
            && !range.contains('<')
        {
            return Err(fail(
                "UNSUPPORTED_RUNTIME_VERSION",
                format!("This project asks for Python 3.{minor}; Instant Deploy runs Python 3.{PYTHON_MINOR}."),
                format!("Allow Python 3.{PYTHON_MINOR} (requires-python = \">=3.{PYTHON_MINOR}\") if your code works on it."),
            ));
        }
    }
    let install = if tree.has("requirements.txt") {
        "pip install --no-cache-dir -r requirements.txt".to_string()
    } else if tree.has("Pipfile") {
        "pip install --no-cache-dir pipenv && pipenv requirements > /tmp/req.txt && pip install --no-cache-dir -r /tmp/req.txt".to_string()
    } else {
        "pip install --no-cache-dir .".to_string()
    };
    let dep = |d: &str| {
        all.lines().any(|l| l.trim_start().trim_start_matches(['"', '\'']).starts_with(d)) || all.contains(&format!("\"{d}")) || all.contains(&format!("{d} ="))
    };
    if dep("django") || tree.has("manage.py") {
        let settings = tree.files.iter().find(|f| f.ends_with("/settings.py") && f.matches('/').count() == 1).cloned();
        let Some(settings) = settings else {
            return Err(fail(
                "NO_ENTRYPOINT",
                "Django project without <project>/settings.py.",
                "Keep manage.py and your project package (with settings.py and wsgi.py) at the root.",
            ));
        };
        let module = settings.trim_end_matches("/settings.py").to_string();
        let mut p = python_plan(
            "django",
            format!("python manage.py migrate --noinput || true; gunicorn {module}.wsgi --bind 0.0.0.0:$PORT --workers 2"),
            format!("{install} && pip install --no-cache-dir gunicorn"),
        );
        p.build = Some(". /app/.venv/bin/activate && python manage.py collectstatic --noinput || true".into());
        return Ok(p);
    }
    if dep("fastapi") {
        let module = python_module_with(tree, "FastAPI(").unwrap_or_else(|| "main".into());
        return Ok(python_plan(
            "fastapi",
            format!("uvicorn {module}:app --host 0.0.0.0 --port $PORT"),
            format!("{install} && pip install --no-cache-dir uvicorn"),
        ));
    }
    if dep("flask") {
        let module = python_module_with(tree, "Flask(").unwrap_or_else(|| "app".into());
        return Ok(python_plan(
            "flask",
            format!("gunicorn {module}:app --bind 0.0.0.0:$PORT --workers 2"),
            format!("{install} && pip install --no-cache-dir gunicorn"),
        ));
    }
    if dep("streamlit") {
        let file = ["streamlit_app.py", "app.py", "main.py"].iter().find(|f| tree.has(f)).unwrap_or(&"app.py");
        return Ok(python_plan("streamlit", format!("streamlit run {file} --server.port $PORT --server.address 0.0.0.0 --server.headless true"), install));
    }
    Err(fail(
        "UNSUPPORTED_FRAMEWORK",
        "This Python project does not use Django, Flask, FastAPI or Streamlit.",
        "Instant Deploy runs Django, Flask, FastAPI and Streamlit apps. Add the framework to requirements.txt.",
    ))
}

fn detect_php(tree: &Tree) -> Result<Plan, InstantError> {
    let composer: Value = tree.text("composer.json").and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null);
    let require = |d: &str| composer.get("require").and_then(|r| r.get(d)).is_some();
    let packages: Vec<String> = [
        "php83",
        "php83-phar",
        "php83-mbstring",
        "php83-openssl",
        "php83-curl",
        "php83-pdo",
        "php83-pdo_mysql",
        "php83-pdo_pgsql",
        "php83-pdo_sqlite",
        "php83-mysqli",
        "php83-tokenizer",
        "php83-xml",
        "php83-dom",
        "php83-xmlwriter",
        "php83-fileinfo",
        "php83-ctype",
        "php83-session",
        "php83-iconv",
        "php83-zip",
        "php83-gd",
        "php83-intl",
        "php83-bcmath",
        "php83-simplexml",
        "composer",
    ]
    .map(String::from)
    .to_vec();
    let install = tree.has("composer.json").then(|| "composer install --no-dev --no-interaction --prefer-dist --optimize-autoloader".to_string());
    let plan = |framework: &str, build: Option<String>, start: String| Plan {
        framework: framework.into(),
        runtime: "php8.3".into(),
        packages: packages.clone(),
        install: install.clone(),
        build,
        serve: Serve::Process { start },
        port: 8000,
        env: vec![("PHP_CLI_SERVER_WORKERS".into(), "4".into())],
        databases: vec![],
    };
    if require("laravel/framework") || tree.has("artisan") {
        return Ok(plan(
            "laravel",
            Some("[ -f .env ] || cp .env.example .env 2>/dev/null || touch .env; grep -q '^APP_KEY=base64' .env || php artisan key:generate --force; php artisan storage:link || true".into()),
            "php artisan config:cache || true; php artisan migrate --force || true; php artisan serve --host=0.0.0.0 --port=$PORT".into(),
        ));
    }
    if require("symfony/framework-bundle") {
        return Ok(plan("symfony", None, "php -S 0.0.0.0:$PORT -t public".into()));
    }
    if tree.has("wp-config.php") || tree.has("wp-config-sample.php") || tree.has("wp-login.php") {
        return Ok(plan("wordpress", None, "php -S 0.0.0.0:$PORT -t .".into()));
    }
    let docroot = if tree.has("public/index.php") { "public" } else { "." };
    Ok(plan("php", None, format!("php -S 0.0.0.0:$PORT -t {docroot}")))
}

fn simple(framework: &str, runtime: &str, packages: &[&str], install: Option<&str>, build: Option<String>, start: String, port: u16) -> Plan {
    Plan {
        framework: framework.into(),
        runtime: runtime.into(),
        packages: packages.iter().map(|s| s.to_string()).collect(),
        install: install.map(str::to_string),
        build,
        serve: Serve::Process { start },
        port,
        env: vec![],
        databases: vec![],
    }
}

fn toml_value(text: &str, section: &str, key: &str) -> Option<String> {
    let mut in_section = false;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_section = l == format!("[{section}]");
            continue;
        }
        if in_section
            && let Some((k, v)) = l.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim().trim_matches('"').to_string());
        }
    }
    None
}

/// Detects how to run the project at the root of `tree`. `subprojects` lists folders one level
/// down that look like projects (for the monorepo hint).
pub fn detect(tree: &Tree, subprojects: &[String]) -> Result<Plan, InstantError> {
    let mut plan = detect_runtime(tree, subprojects)?;
    plan.databases = detect_databases(tree);
    Ok(plan)
}

fn detect_runtime(tree: &Tree, subprojects: &[String]) -> Result<Plan, InstantError> {
    let dockerfile_only = tree.has("Dockerfile")
        && !["package.json", "requirements.txt", "pyproject.toml", "composer.json", "go.mod", "Cargo.toml", "Gemfile", "index.html", "index.php"]
            .iter()
            .any(|f| tree.has(f));
    if dockerfile_only {
        return Err(fail(
            "DOCKERFILE_NOT_SUPPORTED",
            "Only a Dockerfile was found: Instant Deploy builds projects from their source, not from Dockerfiles yet.",
            "Deploy the project folder itself (with its package.json, requirements.txt, go.mod...). Need Docker? Use a VPS.",
        ));
    }
    if let Some(text) = tree.text("package.json") {
        let pkg: Value = serde_json::from_str(text).map_err(|e| {
            fail("INVALID_PACKAGE_JSON", format!("package.json is not valid JSON ({e})."), "Fix package.json (a missing comma or quote) and deploy again.")
        })?;
        return detect_node(tree, &pkg);
    }
    if tree.has("deno.json") || tree.has("deno.jsonc") {
        let cfg = tree.text("deno.json").or(tree.text("deno.jsonc")).unwrap_or("");
        let start = if cfg.contains("\"start\"") {
            "deno task start".to_string()
        } else {
            let main = ["main.ts", "server.ts", "mod.ts", "main.js"].iter().find(|f| tree.has(f)).unwrap_or(&"main.ts");
            format!("deno run --allow-net --allow-env --allow-read {main}")
        };
        return Ok(simple("deno", "deno", &["deno"], None, None, start, 8000));
    }
    if tree.has("requirements.txt") || tree.has("pyproject.toml") || tree.has("Pipfile") || tree.has("manage.py") {
        return detect_python(tree);
    }
    if tree.has("composer.json") || tree.has("wp-config.php") || tree.has("wp-config-sample.php") || tree.has("index.php") || tree.has("public/index.php") {
        return detect_php(tree);
    }
    if tree.has("go.mod") {
        let main = if tree.has("main.go") {
            ".".to_string()
        } else {
            tree.files
                .iter()
                .find(|f| f.starts_with("cmd/") && f.ends_with("/main.go"))
                .map(|f| format!("./{}", f.trim_end_matches("/main.go")))
                .unwrap_or_else(|| ".".into())
        };
        return Ok(simple(
            "go",
            "go",
            &["go", "git"],
            Some("go mod download"),
            Some(format!("CGO_ENABLED=0 go build -o /app/.kh/app {main}")),
            "/app/.kh/app".into(),
            8080,
        ));
    }
    if let Some(cargo) = tree.text("Cargo.toml") {
        let name = toml_value(cargo, "package", "name").unwrap_or_else(|| "app".into());
        return Ok(simple(
            "rust",
            "rust",
            &["cargo", "rust", "build-base", "openssl-dev", "pkgconf"],
            None,
            Some("cargo build --release".into()),
            format!("./target/release/{name}"),
            8080,
        ));
    }
    if let Some(gemfile) = tree.text("Gemfile") {
        let packages =
            ["ruby", "ruby-dev", "ruby-bundler", "build-base", "libffi-dev", "yaml-dev", "postgresql-dev", "mariadb-dev", "sqlite-dev", "tzdata", "nodejs"];
        let install = Some("bundle config set --local without 'development test' && bundle install");
        if gemfile.contains("\"rails\"") || gemfile.contains("'rails'") {
            let mut p = simple(
                "rails",
                "ruby",
                &packages,
                install,
                Some("bundle exec rails assets:precompile || true".into()),
                "bundle exec rails db:migrate || true; bundle exec rails server -b 0.0.0.0 -p $PORT".into(),
                3000,
            );
            p.env =
                vec![("RAILS_ENV".into(), "production".into()), ("RAILS_SERVE_STATIC_FILES".into(), "1".into()), ("RAILS_LOG_TO_STDOUT".into(), "1".into())];
            return Ok(p);
        }
        let start = if tree.has("config.ru") { "bundle exec rackup -o 0.0.0.0 -p $PORT" } else { "bundle exec ruby app.rb -o 0.0.0.0 -p $PORT" };
        return Ok(simple("sinatra", "ruby", &packages, install, None, start.into(), 4567));
    }
    if tree.has("pom.xml") || tree.has("build.gradle") || tree.has("build.gradle.kts") {
        let (packages, build): (&[&str], &str) = if tree.has("pom.xml") {
            (
                &["openjdk21-jdk", "maven"],
                "if [ -x ./mvnw ]; then ./mvnw -q -DskipTests package; else mvn -q -DskipTests package; fi; cp $(ls target/*.jar | grep -v plain | head -n1) /app/.kh/app.jar",
            )
        } else {
            (
                &["openjdk21-jdk", "gradle"],
                "if [ -x ./gradlew ]; then ./gradlew -q bootJar; else gradle -q bootJar; fi; cp $(ls build/libs/*.jar | grep -v plain | head -n1) /app/.kh/app.jar",
            )
        };
        return Ok(simple("spring-boot", "java21", packages, None, Some(build.into()), "java -Xmx384m -jar /app/.kh/app.jar --server.port=$PORT".into(), 8080));
    }
    if let Some(csproj) = tree.any_ext(".csproj") {
        let name = csproj.trim_end_matches(".csproj").to_string();
        let mut p = simple(
            "dotnet",
            "dotnet8",
            &["dotnet8-sdk", "icu-libs"],
            None,
            Some(format!("dotnet publish {csproj} -c Release -o /app/.kh/out")),
            format!("dotnet /app/.kh/out/{name}.dll"),
            8080,
        );
        p.env = vec![("ASPNETCORE_URLS".into(), "http://0.0.0.0:8080".into()), ("DOTNET_CLI_TELEMETRY_OPTOUT".into(), "1".into())];
        return Ok(p);
    }
    for dir in [".", "public", "dist", "build", "www", "site"] {
        let index = if dir == "." { "index.html".to_string() } else { format!("{dir}/index.html") };
        if tree.has(&index) {
            return Ok(Plan {
                framework: "static".into(),
                runtime: "static".into(),
                packages: vec![],
                install: None,
                build: None,
                serve: Serve::Static { dir: dir.into(), spa: false },
                port: 8080,
                env: vec![],
                databases: vec![],
            });
        }
    }
    Err(no_entrypoint(subprojects))
}

/// Database engines the project seems to use (postgres, mysql, mongodb, redis).
pub fn detect_databases(tree: &Tree) -> Vec<String> {
    let mut found: Vec<&str> = Vec::new();
    let mut add = |e: &'static str| {
        if !found.contains(&e) {
            found.push(e);
        }
    };
    if let Some(schema) = tree.text("prisma/schema.prisma") {
        for (needle, engine) in [("\"postgresql\"", "postgres"), ("\"postgres\"", "postgres"), ("\"mysql\"", "mysql"), ("\"mongodb\"", "mongodb")] {
            if schema.contains(needle) {
                add(engine);
            }
        }
    }
    let env = [".env.example", ".env.sample", ".env"].iter().filter_map(|f| tree.text(f)).collect::<Vec<_>>().join("\n");
    for line in env.lines() {
        let l = line.trim();
        let value = l.split_once('=').map(|(_, v)| v.trim().trim_matches(['"', '\''])).unwrap_or("");
        if l.starts_with("MONGODB_URI") || l.starts_with("MONGO_URL") || value.starts_with("mongodb") {
            add("mongodb");
        }
        if l.starts_with("REDIS_URL") || value.starts_with("redis://") {
            add("redis");
        }
        if value.starts_with("postgres") || l.starts_with("DB_CONNECTION=pgsql") {
            add("postgres");
        }
        if value.starts_with("mysql") || l.starts_with("DB_CONNECTION=mysql") || l.starts_with("DB_CONNECTION=mariadb") {
            add("mysql");
        }
    }
    if let Some(pkg) = tree.text("package.json").and_then(|t| serde_json::from_str::<Value>(t).ok()) {
        for d in pkg_deps(&pkg) {
            match d.as_str() {
                "pg" | "postgres" | "@neondatabase/serverless" => add("postgres"),
                "mysql" | "mysql2" | "mariadb" => add("mysql"),
                "mongoose" | "mongodb" => add("mongodb"),
                "redis" | "ioredis" | "bullmq" => add("redis"),
                _ => {}
            }
        }
    }
    let py = format!("{}\n{}\n{}", tree.text("requirements.txt").unwrap_or(""), tree.text("pyproject.toml").unwrap_or(""), tree.text("Pipfile").unwrap_or(""))
        .to_lowercase();
    for (needle, engine) in [
        ("psycopg", "postgres"),
        ("asyncpg", "postgres"),
        ("mysqlclient", "mysql"),
        ("pymysql", "mysql"),
        ("pymongo", "mongodb"),
        ("motor", "mongodb"),
        ("redis", "redis"),
    ] {
        if py.contains(needle) {
            add(engine);
        }
    }
    for (path, text) in &tree.contents {
        if path.ends_with("settings.py") {
            if text.contains("django.db.backends.postgresql") {
                add("postgres");
            }
            if text.contains("django.db.backends.mysql") {
                add("mysql");
            }
        }
    }
    if tree.has("wp-config.php") || tree.has("wp-config-sample.php") {
        add("mysql");
    }
    if let Some(gem) = tree.text("Gemfile") {
        for (needle, engine) in [("'pg'", "postgres"), ("\"pg\"", "postgres"), ("mysql2", "mysql"), ("mongoid", "mongodb"), ("redis", "redis")] {
            if gem.contains(needle) {
                add(engine);
            }
        }
    }
    if let Some(composer) = tree.text("composer.json") {
        if composer.contains("predis") || composer.contains("phpredis") {
            add("redis");
        }
        if composer.contains("mongodb/") {
            add("mongodb");
        }
    }
    found.into_iter().map(String::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(files: &[(&str, &str)]) -> Tree {
        Tree {
            files: files.iter().map(|(f, _)| f.to_string()).collect(),
            contents: files.iter().filter(|(_, c)| !c.is_empty()).map(|(f, c)| (f.to_string(), c.to_string())).collect(),
        }
    }

    #[test]
    fn next_app() {
        let t = tree(&[
            ("package.json", r#"{"scripts":{"build":"next build","start":"next start"},"dependencies":{"next":"15.0.0","react":"19","pg":"8"}}"#),
            ("pnpm-lock.yaml", ""),
            ("app/page.tsx", ""),
        ]);
        let p = detect(&t, &[]).unwrap();
        assert_eq!(p.framework, "next");
        assert!(p.install.unwrap().contains("pnpm install"));
        assert_eq!(p.build.as_deref(), Some("pnpm run build"));
        assert!(matches!(p.serve, Serve::Process { ref start } if start.contains("next start")));
        assert_eq!(p.databases, vec!["postgres"]);
    }

    #[test]
    fn vite_react_is_a_static_spa() {
        let t = tree(&[
            ("package.json", r#"{"scripts":{"build":"vite build"},"devDependencies":{"vite":"6"},"dependencies":{"react":"19"}}"#),
            ("package-lock.json", ""),
            ("index.html", ""),
        ]);
        let p = detect(&t, &[]).unwrap();
        assert_eq!(p.framework, "vite-react");
        assert!(p.install.unwrap().starts_with("npm ci"));
        assert_eq!(p.serve, Serve::Static { dir: "dist".into(), spa: true });
    }

    #[test]
    fn express_api_with_mongo() {
        let t = tree(&[
            ("package.json", r#"{"main":"server.js","dependencies":{"express":"4","mongoose":"8"}}"#),
            ("server.js", ""),
            (".env.example", "REDIS_URL=redis://localhost\n"),
        ]);
        let p = detect(&t, &[]).unwrap();
        assert_eq!(p.framework, "express");
        assert_eq!(p.serve, Serve::Process { start: "node server.js".into() });
        assert_eq!(p.databases, vec!["redis", "mongodb"]);
    }

    #[test]
    fn django_project() {
        let t = tree(&[
            ("requirements.txt", "Django==5.1\npsycopg[binary]\n"),
            ("manage.py", ""),
            ("mysite/settings.py", "DATABASES = {'default': {'ENGINE': 'django.db.backends.postgresql'}}"),
            ("mysite/wsgi.py", ""),
        ]);
        let p = detect(&t, &[]).unwrap();
        assert_eq!(p.framework, "django");
        assert!(matches!(p.serve, Serve::Process { ref start } if start.contains("gunicorn mysite.wsgi")));
        assert_eq!(p.databases, vec!["postgres"]);
    }

    #[test]
    fn flask_app() {
        let t = tree(&[("requirements.txt", "flask\n"), ("main.py", "from flask import Flask\napp = Flask(__name__)\n")]);
        let p = detect(&t, &[]).unwrap();
        assert_eq!(p.framework, "flask");
        assert!(matches!(p.serve, Serve::Process { ref start } if start.contains("gunicorn main:app")));
    }

    #[test]
    fn laravel_app() {
        let t = tree(&[
            ("composer.json", r#"{"require":{"php":"^8.2","laravel/framework":"^11.0"}}"#),
            ("artisan", ""),
            (".env.example", "DB_CONNECTION=mysql\n"),
            ("public/index.php", ""),
        ]);
        let p = detect(&t, &[]).unwrap();
        assert_eq!(p.framework, "laravel");
        assert!(p.install.unwrap().starts_with("composer install"));
        assert_eq!(p.databases, vec!["mysql"]);
    }

    #[test]
    fn static_site() {
        let p = detect(&tree(&[("index.html", "<h1>hi</h1>"), ("style.css", "")]), &[]).unwrap();
        assert_eq!(p.framework, "static");
        assert_eq!(p.serve, Serve::Static { dir: ".".into(), spa: false });
    }

    #[test]
    fn go_service() {
        let p = detect(&tree(&[("go.mod", "module example.com/x\n"), ("cmd/api/main.go", "")]), &[]).unwrap();
        assert_eq!(p.framework, "go");
        assert!(p.build.unwrap().ends_with("./cmd/api"));
    }

    #[test]
    fn failures_carry_a_code_and_a_hint() {
        let e = detect(&tree(&[("README.md", "")]), &[]).unwrap_err();
        assert_eq!(e.code, "NO_ENTRYPOINT");
        assert!(!e.hint.is_empty());
        let e = detect(&tree(&[("README.md", "")]), &["web".into(), "api".into()]).unwrap_err();
        assert_eq!(e.code, "MONOREPO_ROOT_REQUIRED");
        let e = detect(&tree(&[("package.json", r#"{"engines":{"node":">=24"},"dependencies":{"next":"15"}}"#)]), &[]).unwrap_err();
        assert_eq!(e.code, "UNSUPPORTED_RUNTIME_VERSION");
        let e = detect(&tree(&[("package.json", "{nope")]), &[]).unwrap_err();
        assert_eq!(e.code, "INVALID_PACKAGE_JSON");
        let e = detect(&tree(&[("Dockerfile", "FROM node")]), &[]).unwrap_err();
        assert_eq!(e.code, "DOCKERFILE_NOT_SUPPORTED");
        let e = detect(&tree(&[("package.json", r#"{"dependencies":{"@sveltejs/kit":"2"}}"#)]), &[]).unwrap_err();
        assert_eq!(e.code, "UNSUPPORTED_ADAPTER");
    }

    #[test]
    fn wanted_files_are_the_key_files() {
        let files: Vec<String> =
            ["package.json", "src/index.ts", "mysite/settings.py", "a/b/settings.py", "App.csproj"].iter().map(|s| s.to_string()).collect();
        assert_eq!(Tree::wanted(&files), vec!["package.json", "mysite/settings.py", "App.csproj"]);
    }
}
