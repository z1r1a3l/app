import { describe, expect, it } from "vitest";
import { descriptionHtml } from "./description-html";

function render(markdown: string) {
  const result = document.createElement("div");
  result.innerHTML = descriptionHtml(markdown);
  return result;
}

describe("character description Markdown", () => {
  it("turns an image markdown into a sanitized img", () => {
    const html = render("Hello ![portrait](https://cdn.example/pic.png) world");
    const image = html.querySelector("img");
    expect(image?.getAttribute("src")).toBe("https://cdn.example/pic.png");
    expect(image?.getAttribute("alt")).toBe("portrait");
    expect(image?.getAttribute("loading")).toBe("lazy");
    expect(image?.getAttribute("referrerpolicy")).toBe("no-referrer");
  });

  it("keeps bold and italic alongside images", () => {
    const html = render("**Bold** and *italic*\n\n![x](https://cdn.example/a.jpg)");
    expect(html.querySelector("strong")?.textContent).toBe("Bold");
    expect(html.querySelector("em")?.textContent).toBe("italic");
    expect(html.querySelector("img")?.getAttribute("src")).toBe("https://cdn.example/a.jpg");
  });

  it("strips scripts, event handlers and unsafe URLs", () => {
    const html = render(
      `<script>alert(1)</script>![x](javascript:alert(1))<img src="https://ok.example/a.png" onerror="alert(1)">[bad](javascript:alert(1))`,
    );
    expect(html.querySelector("script")).toBeNull();
    expect(html.querySelector("[onerror],[onclick]")).toBeNull();
    expect(
      [...html.querySelectorAll("img")].every((image) => image.getAttribute("src")?.startsWith("https://")),
    ).toBe(true);
    expect([...html.querySelectorAll("a")].every((anchor) => !anchor.hasAttribute("href"))).toBe(true);
  });
});
