//! `ezdxf.r12strict.R12NameTranslator`.

use std::collections::{HashMap, HashSet};

const MAX_LEN: usize = 31;

#[derive(Default)]
pub struct R12NameTranslator {
    pub translated: HashMap<String, String>,
    pub used: HashSet<String>,
}

fn valid(c: char) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '$' | '_' | '-')
}

fn sanitize(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    let new: Vec<char> = chars.iter().take(MAX_LEN).map(|&c| if valid(c) { c } else { '_' }).collect();
    if chars[0] == '*' {
        let mut s = String::from("*");
        s.extend(new.iter().skip(1).take(MAX_LEN - 1));
        return s;
    }
    new.into_iter().collect()
}

impl R12NameTranslator {
    pub fn translate(&mut self, name: &str) -> String {
        let name = name.to_uppercase();
        if let Some(r) = self.translated.get(&name) {
            return r.clone();
        }
        let r12 = self.unique(sanitize(&name));
        self.translated.insert(name, r12.clone());
        r12
    }

    fn unique(&mut self, name0: String) -> String {
        let mut name = name0.clone();
        let mut counter = 0usize;
        while self.used.contains(&name) {
            let ext = counter.to_string();
            let keep: String = name0.chars().take(MAX_LEN - ext.len()).collect();
            name = keep + &ext;
            counter += 1;
        }
        self.used.insert(name.clone());
        name
    }
}
