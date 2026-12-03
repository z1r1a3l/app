/**
 * Fork-only: a message whose regex output carries HTML/CSS, rendered in its
 * own Shadow DOM so its styles never leak into the app (or other messages)
 * and the app's styles never break it.
 */
import { useDeferredValue, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { renderRichHtml } from "./rich-html";
import { HUD_BASE_CSS } from "./mobile-hud";

const BASE_CSS = HUD_BASE_CSS;

export function RichMessageBody({ text }: { text: string }) {
  const host = useRef<HTMLDivElement>(null);
  const deferred = useDeferredValue(text);
  const fresh = useMemo(() => renderRichHtml(deferred), [deferred]);
  // fork: never swap the DOM while a finger or mouse is down inside the HUD;
  // a rewrite between pointerdown and click lands the tap on a detached node.
  const pressed = useRef(false);
  const [html, setHtml] = useState(fresh);
  const latest = useRef(fresh);
  useEffect(() => {
    latest.current = fresh;
    if (!pressed.current) setHtml(fresh);
  }, [fresh]);
  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const down = () => { pressed.current = true; };
    const up = () => {
      if (!pressed.current) return;
      pressed.current = false;
      // let the click land first
      window.setTimeout(() => setHtml(latest.current), 0);
    };
    element.addEventListener("pointerdown", down);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
    return () => {
      element.removeEventListener("pointerdown", down);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
    };
  }, []);
  useLayoutEffect(() => {
    const element = host.current;
    if (!element) return;
    const root = element.shadowRoot ?? element.attachShadow({ mode: "open" });
    let content = root.querySelector<HTMLDivElement>(".lettuce-rich");
    if (!content) {
      const base = document.createElement("style");
      base.textContent = BASE_CSS;
      content = document.createElement("div");
      content.className = "lettuce-rich";
      root.append(base, content);
    }
    // Keep open disclosures and checked controls open across re-renders
    // while a reply streams.
    const open = [...content.querySelectorAll("details")].map((d) => d.open);
    const checked = [...content.querySelectorAll<HTMLInputElement>("input")].map((i) => i.checked);
    content.innerHTML = html;
    const details = content.querySelectorAll("details");
    open.forEach((value, index) => {
      const d = details[index];
      if (d && value) d.open = true;
    });
    const inputs = content.querySelectorAll<HTMLInputElement>("input");
    checked.forEach((value, index) => {
      const input = inputs[index];
      if (input && (input.type === "checkbox" || input.type === "radio") && value) input.checked = true;
    });
  }, [html]);
  // fork: offscreen HUDs skip layout and paint (item 9); `auto` keeps the last measured height.
  return <div ref={host} data-rich-message="" className="select-text w-full [content-visibility:auto] [contain-intrinsic-size:auto_480px]" />;
}
