//! Every command the window may call has to be listed three times: registered in `lib.rs`,
//! declared in `build.rs` (so each window's capability can name it) and allowed for the main
//! window in `capabilities/default.json`. A command missing from the last two is refused in the
//! app while the browser tests, which stand in for the core, still pass. This test keeps the three
//! lists in step.

#[cfg(test)]
mod tests {
    fn registered() -> Vec<String> {
        let lib = include_str!("lib.rs");
        let start = lib.find("generate_handler![").expect("the command list");
        let end = start + lib[start..].find("])").expect("its end");
        lib[start + "generate_handler![".len()..end]
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("//"))
            .map(|l| l.trim_end_matches(',').rsplit("::").next().unwrap_or_default().to_string())
            .collect()
    }

    #[test]
    fn every_registered_command_is_declared_and_allowed_for_the_main_window() {
        let declared = include_str!("../build.rs");
        let allowed = include_str!("../capabilities/default.json");
        let mut missing = Vec::new();
        for name in registered() {
            if !declared.contains(&format!("\"{name}\"")) {
                missing.push(format!("{name} (build.rs)"));
            }
            let permission = format!("\"allow-{}\"", name.replace('_', "-"));
            if !allowed.contains(&permission) {
                missing.push(format!("{name} (capabilities/default.json)"));
            }
        }
        assert!(missing.is_empty(), "not declared or allowed: {missing:#?}");
    }
}
