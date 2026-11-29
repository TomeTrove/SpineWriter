//! Script injected into read-aloud chapters so the reader can highlight the sentence being
//! spoken. It only acts on messages from the parent window, and the page's own scripts
//! stay blocked: the injected script carries a per-response nonce, the only one allowed.

/// What the parent sends and receives:
/// - `{type: "active", id, cls}`: highlight element `id` with class `cls`
///   (the book's `media:active-class`, or a default) and scroll it into view.
/// - `{type: "playing", playing, cls}`: toggle `cls` on the root element.
/// - sends `{type: "ready"}` after loading, and `{type: "click", id}` when an element with
///   an id is clicked (links keep working).
pub const SCRIPT: &str = r#"(function () {
  var DEFAULT_CLASS = "sw-active";
  var current = null;
  var currentClass = null;
  var style = document.createElement("style");
  style.textContent = "." + DEFAULT_CLASS + "{background-color:#ffe27a;color:#000}";
  document.head.appendChild(style);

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

/// Content-Security-Policy for a read-aloud chapter: only the injected script (with this
/// nonce) may run. Everything else matches the normal reader policy.
pub fn overlay_csp(nonce: &str) -> String {
    format!(
        "script-src 'nonce-{nonce}'; object-src 'none'; default-src epub: http://epub.localhost data:; style-src epub: http://epub.localhost 'unsafe-inline'"
    )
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
    fn overlay_csp_allows_only_the_nonce() {
        let csp = overlay_csp("n0nce");
        assert!(csp.starts_with("script-src 'nonce-n0nce'"));
        assert!(!csp.contains("unsafe-inline'; script"));
        assert!(csp.contains("object-src 'none'"));
    }

    #[test]
    fn the_script_only_trusts_the_parent_window() {
        assert!(SCRIPT.contains("event.source !== window.parent"));
    }
}
