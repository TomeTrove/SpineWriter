//! Script injected into every chapter the Reader shows. It highlights the sentence being read
//! aloud, and applies the Reader's appearance. It only acts on messages from the parent window,
//! and the book's own scripts stay blocked: the injected script carries a per-response nonce,
//! the only one allowed.

/// Largest appearance CSS that is put into a page.
pub const MAX_APPEARANCE_CSS: usize = 8 * 1024;

/// What the parent sends and receives:
/// - `{type: "active", id, cls}`: highlight element `id` with class `cls`
///   (the book's `media:active-class`, or a default) and scroll it into view.
/// - `{type: "playing", playing, cls}`: toggle `cls` on the root element.
/// - `{type: "appearance", css}`: replace the Reader's appearance style with `css`.
/// - sends `{type: "ready"}` after loading, and `{type: "click", id}` when an element with
///   an id is clicked (links keep working).
pub const SCRIPT: &str = r#"(function () {
  var DEFAULT_CLASS = "sw-active";
  var current = null;
  var currentClass = null;
  var style = document.createElement("style");
  style.textContent = "." + DEFAULT_CLASS + "{background-color:#ffe27a;color:#000}";
  document.head.appendChild(style);

  function appearanceStyle() {
    var el = document.getElementById("sw-appearance");
    if (!el) {
      el = document.createElement("style");
      el.id = "sw-appearance";
      (document.head || document.documentElement).appendChild(el);
    }
    return el;
  }

  function highlight(id, cls) {
    if (current) current.classList.remove(currentClass);
    current = null;
    if (!id) return;
    var node = document.getElementById(id);
    if (!node) return;
    currentClass = cls || DEFAULT_CLASS;
    node.classList.add(currentClass);
    current = node;
    var r = node.getBoundingClientRect();
    if (r.top < 0 || r.bottom > window.innerHeight) {
      node.scrollIntoView({ block: "center", behavior: "smooth" });
    }
  }

  window.addEventListener("message", function (event) {
    if (event.source !== window.parent) return;
    var m = event.data || {};
    if (m.type === "active") highlight(m.id, m.cls);
    else if (m.type === "playing" && m.cls) {
      document.documentElement.classList.toggle(m.cls, !!m.playing);
    } else if (m.type === "appearance") {
      appearanceStyle().textContent = String(m.css || "");
    }
  });

  document.addEventListener("click", function (event) {
    var node = event.target;
    while (node && node.nodeType === 1 && !node.id) node = node.parentElement;
    if (node && node.id) {
      window.parent.postMessage({ type: "click", id: node.id }, "*");
    }
  }, true);

  window.parent.postMessage({ type: "ready" }, "*");
})();"#;

/// Content-Security-Policy for a chapter in the Reader: only the injected script (with this nonce)
/// may run. Everything else is limited to the book itself.
pub fn page_csp(nonce: &str) -> String {
    format!(
        "script-src 'nonce-{nonce}'; object-src 'none'; default-src epub: http://epub.localhost data:; style-src epub: http://epub.localhost 'unsafe-inline'"
    )
}

/// Puts the Reader's appearance CSS in the chapter's head, so the first paint already has it.
/// Returns the page unchanged when there is no CSS, no head, or the CSS is too large or could end
/// the style element early.
pub fn inject_style(xhtml: &str, css: &str) -> String {
    if css.is_empty() || css.len() > MAX_APPEARANCE_CSS || css.contains("]]>") {
        return xhtml.to_string();
    }
    let tag = format!("<style id=\"sw-appearance\"><![CDATA[\n{css}\n]]></style>\n");
    match xhtml.find("</head>") {
        Some(i) => format!("{}{}{}", &xhtml[..i], tag, &xhtml[i..]),
        None => xhtml.to_string(),
    }
}

/// Adds the script just before `</body>` (or `</html>`), with the nonce attribute and the
/// body wrapped in CDATA so the XHTML stays well formed.
pub fn inject(xhtml: &str, nonce: &str) -> String {
    let tag = format!(
        "<script nonce=\"{nonce}\" type=\"text/javascript\"><![CDATA[\n{SCRIPT}\n]]></script>\n"
    );
    let at = xhtml
        .rfind("</body>")
        .or_else(|| xhtml.rfind("</html>"));
    match at {
        Some(i) => format!("{}{}{}", &xhtml[..i], tag, &xhtml[i..]),
        None => xhtml.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p id=\"a\">x</p></body></html>";

    #[test]
    fn injects_before_the_closing_body_with_the_nonce() {
        let out = inject(PAGE, "abc123");
        let script_at = out.find("<script nonce=\"abc123\"").expect("script injected");
        let body_at = out.find("</body>").unwrap();
        assert!(script_at < body_at);
        assert!(out.contains("<![CDATA["));
        assert!(out.ends_with("</html>"));
    }

    #[test]
    fn falls_back_to_html_then_leaves_unknown_documents_alone() {
        let no_body = "<html><p>x</p></html>";
        assert!(inject(no_body, "n").find("<script").unwrap() < no_body.find("</html>").unwrap() + 10);
        assert_eq!(inject("<p>fragment</p>", "n"), "<p>fragment</p>");
    }

    #[test]
    fn page_csp_allows_only_the_nonce() {
        let csp = page_csp("n0nce");
        assert!(csp.starts_with("script-src 'nonce-n0nce'"));
        assert!(!csp.contains("unsafe-inline'; script"));
        assert!(csp.contains("object-src 'none'"));
    }

    #[test]
    fn appearance_goes_into_the_head_before_the_body() {
        let page = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>T</title></head><body><p>x</p></body></html>";
        let out = inject_style(page, "html{background-color:#000 !important}");
        let style_at = out.find("<style id=\"sw-appearance\"").expect("style injected");
        assert!(style_at < out.find("</head>").unwrap());
        assert!(out.contains("<![CDATA[\nhtml{background-color:#000 !important}\n]]>"));
    }

    #[test]
    fn no_css_or_no_head_leaves_the_page_alone() {
        let page = "<html><head></head><body/></html>";
        assert_eq!(inject_style(page, ""), page);
        assert_eq!(inject_style("<p>fragment</p>", "p{color:red}"), "<p>fragment</p>");
    }

    #[test]
    fn oversized_css_or_a_cdata_end_is_refused() {
        let page = "<html><head></head><body/></html>";
        let big = "a".repeat(MAX_APPEARANCE_CSS + 1);
        assert_eq!(inject_style(page, &big), page);
        assert_eq!(inject_style(page, "p{}]]></style><script>x</script>"), page);
    }

    #[test]
    fn the_script_applies_the_appearance_message() {
        assert!(SCRIPT.contains("m.type === \"appearance\""));
        assert!(SCRIPT.contains("sw-appearance"));
    }

    #[test]
    fn the_script_only_trusts_the_parent_window() {
        assert!(SCRIPT.contains("event.source !== window.parent"));
    }
}
