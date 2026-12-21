//! 离线 HTML 导出与浏览器打印用的 LaTeX → MathML 转换（零 JS）。
//!
//! 只覆盖常见数学写法（分式、根式、上下标、希腊字母、常用运算符、text/mathbf、
//! aligned/cases/matrix 等环境）；认不出的命令按普通标识符输出，不报错。
//! 思路参考 MarkVerse（MIT）的轻量 MathML 转换器，SoloMD 按 NSH/Rust 习惯重写。

pub fn latex_to_mathml(latex: &str, display: bool) -> String {
    let inner = Parser::new(latex.trim()).parse_until(None);
    let mode = if display { "block" } else { "inline" };
    format!(
        "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"{mode}\"><mrow>{inner}</mrow></math>"
    )
}

fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.bump();
        }
    }

    fn parse_until(&mut self, stop: Option<char>) -> String {
        let mut out = String::new();
        while let Some(ch) = self.peek() {
            if stop == Some(ch) {
                self.bump();
                break;
            }
            if ch.is_whitespace() {
                self.bump();
                continue;
            }
            if let Some(atom) = self.parse_scripted() {
                out.push_str(&atom);
            } else {
                self.bump();
            }
        }
        out
    }

    fn parse_scripted(&mut self) -> Option<String> {
        let base = self.parse_atom()?;
        let mut sub: Option<String> = None;
        let mut sup: Option<String> = None;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('_') if sub.is_none() => {
                    self.bump();
                    sub = Some(self.parse_group());
                }
                Some('^') if sup.is_none() => {
                    self.bump();
                    sup = Some(self.parse_group());
                }
                _ => break,
            }
        }
        Some(match (sub, sup) {
            (Some(lo), Some(hi)) => format!("<msubsup>{base}{lo}{hi}</msubsup>"),
            (Some(lo), None) => format!("<msub>{base}{lo}</msub>"),
            (None, Some(hi)) => format!("<msup>{base}{hi}</msup>"),
            (None, None) => base,
        })
    }

    fn parse_group(&mut self) -> String {
        self.skip_ws();
        if self.peek() == Some('{') {
            self.bump();
            format!("<mrow>{}</mrow>", self.parse_until(Some('}')))
        } else {
            self.parse_atom().unwrap_or_else(|| "<mrow></mrow>".into())
        }
    }

    fn parse_atom(&mut self) -> Option<String> {
        self.skip_ws();
        let ch = self.peek()?;
        match ch {
            '{' => {
                self.bump();
                Some(format!("<mrow>{}</mrow>", self.parse_until(Some('}'))))
            }
            '}' => None,
            '\\' => {
                self.bump();
                Some(self.parse_command())
            }
            '0'..='9' => {
                let start = self.pos;
                while self
                    .peek()
                    .is_some_and(|c| c.is_ascii_digit() || c == '.')
                {
                    self.bump();
                }
                Some(format!(
                    "<mn>{}</mn>",
                    escape_xml(&self.src[start..self.pos])
                ))
            }
            c if c.is_alphabetic() => {
                self.bump();
                Some(format!("<mi>{}</mi>", escape_xml(&c.to_string())))
            }
            c => {
                self.bump();
                Some(format!("<mo>{}</mo>", escape_xml(&c.to_string())))
            }
        }
    }

    fn parse_command_name(&mut self) -> &'a str {
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.bump();
        }
        &self.src[start..self.pos]
    }

    fn parse_command(&mut self) -> String {
        let Some(first) = self.peek() else {
            return String::new();
        };
        if !first.is_ascii_alphabetic() {
            self.bump();
            return match first {
                '\\' => "<mspace linebreak=\"newline\" />".into(),
                ',' | ';' | ':' | ' ' => "<mspace width=\"0.2em\" />".into(),
                '!' => String::new(),
                other => format!("<mo>{}</mo>", escape_xml(&other.to_string())),
            };
        }
        let cmd = self.parse_command_name();
        match cmd {
            "frac" | "dfrac" | "tfrac" => {
                let num = self.parse_group();
                let den = self.parse_group();
                format!("<mfrac>{num}{den}</mfrac>")
            }
            "sqrt" => {
                self.skip_ws();
                let root = if self.peek() == Some('[') {
                    self.bump();
                    Some(format!("<mrow>{}</mrow>", self.parse_until(Some(']'))))
                } else {
                    None
                };
                let body = self.parse_group();
                match root {
                    Some(index) => format!("<mroot>{body}{index}</mroot>"),
                    None => format!("<msqrt>{body}</msqrt>"),
                }
            }
            "text" | "textrm" | "operatorname" => {
                self.skip_ws();
                if self.peek() == Some('{') {
                    self.bump();
                    let start = self.pos;
                    let mut depth = 1usize;
                    while let Some(c) = self.bump() {
                        if c == '{' {
                            depth += 1;
                        } else if c == '}' {
                            depth -= 1;
                            if depth == 0 {
                                let end = self.pos - 1;
                                return format!("<mtext>{}</mtext>", escape_xml(&self.src[start..end]));
                            }
                        }
                    }
                    return format!("<mtext>{}</mtext>", escape_xml(&self.src[start..self.pos]));
                }
                String::new()
            }
            "mathbf" | "boldsymbol" => {
                let body = self.parse_group();
                format!("<mstyle mathvariant=\"bold\">{body}</mstyle>")
            }
            "mathrm" => {
                let body = self.parse_group();
                format!("<mstyle mathvariant=\"normal\">{body}</mstyle>")
            }
            "left" | "right" => {
                self.skip_ws();
                match self.peek() {
                    Some('.') => {
                        self.bump();
                        String::new()
                    }
                    Some('\\') => {
                        self.bump();
                        self.parse_command()
                    }
                    Some(c) => {
                        self.bump();
                        format!("<mo stretchy=\"true\">{}</mo>", escape_xml(&c.to_string()))
                    }
                    None => String::new(),
                }
            }
            "begin" => self.parse_environment(),
            "quad" => "<mspace width=\"1em\" />".into(),
            "qquad" => "<mspace width=\"2em\" />".into(),
            _ => self.symbol(cmd),
        }
    }

    fn environment_name(&mut self) -> String {
        self.skip_ws();
        if self.peek() != Some('{') {
            return String::new();
        }
        self.bump();
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c == '}' {
                break;
            }
            self.bump();
        }
        let name = self.src[start..self.pos].trim().to_string();
        if self.peek() == Some('}') {
            self.bump();
        }
        name
    }

    fn parse_environment(&mut self) -> String {
        let env = self.environment_name();
        let end_marker = format!("\\end{{{env}}}");
        let Some(offset) = self.rest().find(&end_marker) else {
            return String::new();
        };
        let content = &self.rest()[..offset];
        self.pos += offset + end_marker.len();
        let mut rows = String::new();
        let mut columns = 0usize;
        for row in content.split("\\\\") {
            let row = row.trim();
            if row.is_empty() {
                continue;
            }
            let cells: Vec<&str> = row.split('&').collect();
            columns = columns.max(cells.len());
            rows.push_str("<mtr>");
            for cell in &cells {
                let inner = Parser::new(cell.trim()).parse_until(None);
                rows.push_str(&format!("<mtd><mrow>{inner}</mrow></mtd>"));
            }
            rows.push_str("</mtr>");
        }
        let table = if matches!(env.as_str(), "aligned" | "align" | "align*") {
            format!("<mtable columnalign=\"right left\">{rows}</mtable>")
        } else if env == "cases" {
            format!("<mtable columnalign=\"left left\">{rows}</mtable>")
        } else {
            let _ = columns;
            format!("<mtable>{rows}</mtable>")
        };
        match env.as_str() {
            "pmatrix" => format!("<mrow><mo>(</mo>{table}<mo>)</mo></mrow>"),
            "bmatrix" => format!("<mrow><mo>[</mo>{table}<mo>]</mo></mrow>"),
            "vmatrix" => format!("<mrow><mo>|</mo>{table}<mo>|</mo></mrow>"),
            "Bmatrix" => format!("<mrow><mo>{{</mo>{table}<mo>}}</mo></mrow>"),
            _ => table,
        }
    }

    fn symbol(&self, cmd: &str) -> String {
        let sym = match cmd {
            "alpha" => "<mi>α</mi>",
            "beta" => "<mi>β</mi>",
            "gamma" => "<mi>γ</mi>",
            "delta" => "<mi>δ</mi>",
            "epsilon" | "varepsilon" => "<mi>ε</mi>",
            "zeta" => "<mi>ζ</mi>",
            "eta" => "<mi>η</mi>",
            "theta" | "vartheta" => "<mi>θ</mi>",
            "iota" => "<mi>ι</mi>",
            "kappa" => "<mi>κ</mi>",
            "lambda" => "<mi>λ</mi>",
            "mu" => "<mi>μ</mi>",
            "nu" => "<mi>ν</mi>",
            "xi" => "<mi>ξ</mi>",
            "pi" => "<mi>π</mi>",
            "rho" => "<mi>ρ</mi>",
            "sigma" => "<mi>σ</mi>",
            "tau" => "<mi>τ</mi>",
            "upsilon" => "<mi>υ</mi>",
            "phi" | "varphi" => "<mi>φ</mi>",
            "chi" => "<mi>χ</mi>",
            "psi" => "<mi>ψ</mi>",
            "omega" => "<mi>ω</mi>",
            "Gamma" => "<mi>Γ</mi>",
            "Delta" => "<mi>Δ</mi>",
            "Theta" => "<mi>Θ</mi>",
            "Lambda" => "<mi>Λ</mi>",
            "Xi" => "<mi>Ξ</mi>",
            "Pi" => "<mi>Π</mi>",
            "Sigma" => "<mi>Σ</mi>",
            "Phi" => "<mi>Φ</mi>",
            "Psi" => "<mi>Ψ</mi>",
            "Omega" => "<mi>Ω</mi>",
            "infty" => "<mi>∞</mi>",
            "partial" => "<mo>∂</mo>",
            "nabla" => "<mo>∇</mo>",
            "sum" => "<mo>∑</mo>",
            "prod" => "<mo>∏</mo>",
            "int" => "<mo>∫</mo>",
            "iint" => "<mo>∬</mo>",
            "oint" => "<mo>∮</mo>",
            "pm" => "<mo>±</mo>",
            "mp" => "<mo>∓</mo>",
            "times" => "<mo>×</mo>",
            "div" => "<mo>÷</mo>",
            "cdot" => "<mo>·</mo>",
            "cdots" => "<mo>⋯</mo>",
            "ldots" | "dots" => "<mo>…</mo>",
            "le" | "leq" => "<mo>≤</mo>",
            "ge" | "geq" => "<mo>≥</mo>",
            "ne" | "neq" => "<mo>≠</mo>",
            "approx" => "<mo>≈</mo>",
            "equiv" => "<mo>≡</mo>",
            "sim" => "<mo>∼</mo>",
            "propto" => "<mo>∝</mo>",
            "to" | "rightarrow" => "<mo>→</mo>",
            "leftarrow" => "<mo>←</mo>",
            "leftrightarrow" => "<mo>↔</mo>",
            "Rightarrow" | "implies" => "<mo>⇒</mo>",
            "Leftarrow" => "<mo>⇐</mo>",
            "Leftrightarrow" | "iff" => "<mo>⇔</mo>",
            "in" => "<mo>∈</mo>",
            "notin" => "<mo>∉</mo>",
            "subset" => "<mo>⊂</mo>",
            "subseteq" => "<mo>⊆</mo>",
            "cup" => "<mo>∪</mo>",
            "cap" => "<mo>∩</mo>",
            "forall" => "<mo>∀</mo>",
            "exists" => "<mo>∃</mo>",
            "emptyset" | "varnothing" => "<mi>∅</mi>",
            "sin" | "cos" | "tan" | "log" | "ln" | "exp" | "lim" | "max" | "min" | "sup"
            | "inf" | "det" | "arg" => return format!("<mi>{cmd}</mi>"),
            _ => return format!("<mi>{}</mi>", escape_xml(cmd)),
        };
        sym.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_common_commands_to_mathml() {
        let out = latex_to_mathml("\\frac{a}{b} + \\sqrt{x^2_1} + \\sum_{i=1}^n i", true);
        assert!(out.starts_with("<math"), "{out}");
        assert!(out.contains("display=\"block\""), "{out}");
        assert!(out.contains("<mfrac>"), "{out}");
        assert!(out.contains("<msqrt>"), "{out}");
        assert!(out.contains("∑"), "{out}");
        assert!(out.contains("<msubsup>"), "{out}");
    }

    #[test]
    fn converts_environments_and_text() {
        let out = latex_to_mathml(
            "\\begin{aligned} a &= b + c \\\\ d &= \\text{中文} \\end{aligned}",
            true,
        );
        assert!(out.contains("<mtable"), "{out}");
        assert!(out.contains("<mtd>"), "{out}");
        assert!(out.contains("<mtext>中文</mtext>"), "{out}");
        let cases = latex_to_mathml("\\begin{cases} 1 & x > 0 \\\\ 0 & x \\le 0 \\end{cases}", false);
        assert!(cases.contains("columnalign=\"left left\""), "{cases}");
    }

    #[test]
    fn escapes_xml_metacharacters() {
        let out = latex_to_mathml("\\text{a < b & c}", false);
        assert!(out.contains("a &lt; b &amp; c"), "{out}");
    }
}
