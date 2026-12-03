import { useMemo } from "react";
import { cn } from "@lettuceai/crisp";
import { descriptionHtml } from "./description-html";

const imageClass =
  "fork-description-md [&_img]:mx-auto [&_img]:my-2 [&_img]:block [&_img]:h-auto [&_img]:max-h-72 [&_img]:max-w-full [&_img]:rounded-lg [&_a]:underline [&_p]:my-1 [&_p:first-child]:mt-0 [&_p:last-child]:mb-0";

/** Sanitized Markdown for character-card descriptions, including `![alt](url)` images. */
export function DescriptionMarkdown({ children, className }: { children: string; className?: string }) {
  const html = useMemo(() => descriptionHtml(children), [children]);
  return <div className={cn(imageClass, className)} dangerouslySetInnerHTML={{ __html: html }} />;
}
