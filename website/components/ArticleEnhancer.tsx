"use client";

import { useEffect } from "react";

/** Adds a copy button to each code block of the article. Runs once the page is shown. */
export function ArticleEnhancer({ target = ".prose-docs" }: { target?: string }) {
  useEffect(() => {
    const blocks = document.querySelectorAll<HTMLElement>(`${target} pre`);
    blocks.forEach((pre) => {
      if (pre.querySelector(".code-copy")) return;
      const button = document.createElement("button");
      button.type = "button";
      button.className = "code-copy";
      button.textContent = "Copy";
      button.addEventListener("click", async () => {
        const text = pre.querySelector("code")?.textContent ?? pre.textContent ?? "";
        try {
          await navigator.clipboard.writeText(text);
          button.textContent = "Copied";
        } catch {
          button.textContent = "Select and copy";
        }
        setTimeout(() => (button.textContent = "Copy"), 1600);
      });
      pre.appendChild(button);
    });
  }, [target]);
  return null;
}
