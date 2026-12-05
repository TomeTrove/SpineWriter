"use client";

import { useEffect, useState } from "react";

/** Switches between light and dark. The choice is saved; until one is made, the system's setting is used. */
export function ThemeToggle() {
  const [dark, setDark] = useState(false);

  useEffect(() => {
    setDark(document.documentElement.classList.contains("dark"));
  }, []);

  function toggle() {
    const next = !dark;
    setDark(next);
    document.documentElement.classList.toggle("dark", next);
    try {
      localStorage.setItem("theme", next ? "dark" : "light");
    } catch {
      // Private browsing can refuse storage; the choice then lasts for this visit only.
    }
  }

  return (
    <button type="button" className="button compact" onClick={toggle} aria-label="Switch light and dark theme" title="Switch theme">
      <span aria-hidden="true">{dark ? "☀" : "☾"}</span>
      <span className="hidden sm:inline">{dark ? "Light" : "Dark"}</span>
    </button>
  );
}
