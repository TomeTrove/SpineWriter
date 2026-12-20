//! The scripts a run may import. The app reads the scripts folder when a run starts and
//! passes the files in as a [`Library`]; the engine never touches the disk. A script
//! imports another with `import "name" as m;`, which loads the package `name/main.rhai`
//! or else the single script `name.rhai`. A path starting with `./` or `../` is relative
//! to the importing file.

use std::cell::RefCell;
use std::collections::HashMap;

use rhai::{Engine, EvalAltResult, Module, ModuleResolver, Position, Scope, Shared};

/// The files of one run's library: each script's id (its path in the scripts folder,
/// with `/` separators) and its source.
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub files: HashMap<String, String>,
}

/// How deep imports may nest.
const MAX_DEPTH: usize = 32;

/// Resolves imports from a [`Library`], once per run: a module is compiled and run the
/// first time it is imported and shared after that.
pub struct Resolver {
    files: HashMap<String, String>,
    cache: RefCell<HashMap<String, Shared<Module>>>,
    /// Ids being loaded now, outermost first: a repeat means an import cycle.
    loading: RefCell<Vec<String>>,
}

impl Resolver {
    /// A resolver over `library`. `main` is the id of the script being run, so a module
    /// that imports it back is reported as a cycle.
    pub fn new(library: Library, main: &str) -> Resolver {
        Resolver {
            files: library.files,
            cache: RefCell::new(HashMap::new()),
            loading: RefCell::new(vec![main.to_string()]),
        }
    }

    /// The ids an import of `path` may name, in the order they are tried.
    fn candidates(from: Option<&str>, path: &str) -> Result<Vec<String>, String> {
        if path.is_empty() || path.contains('\\') || path.starts_with('/') || path.contains(':') {
            return Err(format!("\"{path}\" is not a module path"));
        }
        let relative = path.starts_with("./") || path.starts_with("../");
        let mut parts: Vec<&str> = Vec::new();
        if relative {
            // The importing file's folder is the starting point.
            if let Some((dir, _)) = from.and_then(|f| f.rsplit_once('/')) {
                parts.extend(dir.split('/'));
            }
        }
        for part in path.split('/') {
            match part {
                "" => return Err(format!("\"{path}\" is not a module path")),
                "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        return Err(format!("\"{path}\" goes above the scripts folder"));
                    }
                }
                name => parts.push(name),
            }
        }
        let base = parts.join("/");
        if base.is_empty() {
            return Err(format!("\"{path}\" is not a module path"));
        }
        if base.ends_with(".rhai") {
            return Ok(vec![base]);
        }
        Ok(vec![format!("{base}/main.rhai"), format!("{base}.rhai")])
    }
}

impl ModuleResolver for Resolver {
    fn resolve(
        &self,
        engine: &Engine,
        source: Option<&str>,
        path: &str,
        pos: Position,
    ) -> Result<Shared<Module>, Box<EvalAltResult>> {
        let fail = |message: String| -> Box<EvalAltResult> {
            Box::new(EvalAltResult::ErrorRuntime(message.into(), pos))
        };
        let candidates = Self::candidates(source, path).map_err(fail)?;
        let Some(id) = candidates.iter().find(|c| self.files.contains_key(c.as_str())).cloned() else {
            return Err(fail(format!(
                "module \"{path}\" not found (looked for {})",
                candidates.join(", ")
            )));
        };
        if let Some(module) = self.cache.borrow().get(&id) {
            return Ok(module.clone());
        }
        {
            let loading = self.loading.borrow();
            if loading.contains(&id) {
                let mut chain = loading.clone();
                chain.push(id.clone());
                return Err(fail(format!("imports go round in a circle: {}", chain.join(" -> "))));
            }
            if loading.len() > MAX_DEPTH {
                return Err(fail(format!("imports nest more than {MAX_DEPTH} deep")));
            }
        }
        let source_text = self.files[&id].clone();
        self.loading.borrow_mut().push(id.clone());
        let loaded = load(engine, &id, &source_text, pos);
        self.loading.borrow_mut().pop();
        let module = Shared::new(loaded.map_err(fail)?);
        self.cache.borrow_mut().insert(id, module.clone());
        Ok(module)
    }
}

/// Compiles and runs one module. Its top-level code runs now, with `IMPORTED` true.
fn load(engine: &Engine, id: &str, source: &str, pos: Position) -> Result<Module, String> {
    let mut ast = engine
        .compile(source)
        .map_err(|err| format!("{id}: {err} (line {})", err.position().line().unwrap_or(0)))?;
    ast.set_source(id);
    let mut scope = Scope::new();
    scope.push_constant("IMPORTED", true);
    Module::eval_ast_as_new(scope, &ast, engine)
        .map_err(|err| format!("{id}, imported at line {}: {err}", pos.line().unwrap_or(0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_a_package_or_a_single_script() {
        assert_eq!(Resolver::candidates(None, "tidy").unwrap(), vec!["tidy/main.rhai", "tidy.rhai"]);
        assert_eq!(Resolver::candidates(None, "tidy/util").unwrap(), vec!["tidy/util/main.rhai", "tidy/util.rhai"]);
        assert_eq!(Resolver::candidates(None, "tidy/main.rhai").unwrap(), vec!["tidy/main.rhai"]);
    }

    #[test]
    fn relative_paths_start_at_the_importing_folder() {
        assert_eq!(
            Resolver::candidates(Some("tidy/main.rhai"), "./util").unwrap(),
            vec!["tidy/util/main.rhai", "tidy/util.rhai"]
        );
        assert_eq!(Resolver::candidates(Some("tidy/a/main.rhai"), "../b").unwrap()[1], "tidy/b.rhai");
        assert_eq!(Resolver::candidates(Some("solo.rhai"), "./x").unwrap()[1], "x.rhai");
    }

    #[test]
    fn paths_cannot_leave_the_library() {
        assert!(Resolver::candidates(None, "/etc/x").is_err());
        assert!(Resolver::candidates(None, "C:/x").is_err());
        assert!(Resolver::candidates(None, "a\\b").is_err());
        assert!(Resolver::candidates(Some("tidy.rhai"), "../../x").is_err());
        assert!(Resolver::candidates(None, "a//b").is_err());
    }
}
