import type { CSSProperties } from "react";
import licenseText from "../../../LICENSE?raw";
import batikDark from "./assets/about-batik-dark.jpg";
import batikLight from "./assets/about-batik-light.jpg";
import { BrandMark } from "./BrandMark";
import type { ApplicationInfo } from "./contracts";
import { keepFocusInDialog } from "./dialogFocus";

/** What Nulis is, shared by the welcome screen and About. */
export function ProductCopy() {
  return <>
    <p className="eyebrow">PROFESSIONAL EDITING, BUILT TO SCALE</p>
    <h1>Write, inspect,<br />and understand.</h1>
    <p className="lede">Nulis is an original cross-platform editor foundation for text, code, binary data, and files larger than memory.</p>
  </>;
}

/** Three facts about the core, shared by the welcome screen and About. */
export function ProductFacts({ commandCount, ipcProtocolVersion }: { commandCount: number; ipcProtocolVersion?: number }) {
  return <dl className="foundation-stats"><div><dt>{commandCount}</dt><dd>core commands</dd></div>
    <div><dt>64-bit</dt><dd>file coordinates</dd></div>
    <div><dt>v{ipcProtocolVersion ?? "—"}</dt><dd>IPC contract</dd></div>
  </dl>;
}

/** About Nulis: version, the name, copyright, and the license text on request. */
export function AboutDialog({ info, commandCount, themeKind, licenseOpen, onToggleLicense, onClose }: {
  info: ApplicationInfo | null;
  commandCount: number;
  /** The batik behind the dialog follows the theme's kind. */
  themeKind: string;
  licenseOpen: boolean;
  onToggleLicense: () => void;
  onClose: () => void;
}) {
  return <div className="decision-backdrop" onPointerDown={(event) => {
    if (event.target === event.currentTarget) onClose();
  }}>
    <section className="decision-dialog about-dialog batik" role="dialog" aria-modal="true" aria-labelledby="about-title"
      style={{ "--about-batik": `url(${themeKind === "light" ? batikLight : batikDark})` } as CSSProperties}
      data-batik={themeKind === "light" ? "light" : "dark"}
      onKeyDown={(event) => {
        keepFocusInDialog(event);
        if (event.key === "Escape") onClose();
      }}>
      <header className="about-identity">
        <BrandMark className="brand-mark" />
        <div><h2 id="about-title">Nulis</h2><small>Version {info?.version ?? "—"}</small></div>
      </header>
      {licenseOpen ? <pre className="license-text" tabIndex={0} aria-label="GNU General Public License, version 3">{licenseText}</pre> : <>
        <ProductCopy />
        <p className="about-note"><strong>About the name.</strong> “Nulis” is a Javanese word that means “writing” or “to write”.</p>
        <ProductFacts commandCount={commandCount} ipcProtocolVersion={info?.ipcProtocolVersion} />
        <p className="about-note">Copyright © 2026 Muhammad Edy Suherman.</p>
        <p className="about-note">Nulis is free software: you can redistribute it and/or modify it under the terms of the
          GNU General Public License as published by the Free Software Foundation, either version 3 of the License,
          or (at your option) any later version. It is distributed in the
          hope that it will be useful, but <strong>without any warranty</strong>; without even the implied warranty of
          merchantability or fitness for a particular purpose.</p>
      </>}
      <div className="decision-actions">
        <button type="button" aria-pressed={licenseOpen} onClick={onToggleLicense}>
          {licenseOpen ? "Back" : "View License"}</button>
        <button autoFocus type="button" onClick={onClose}>Close</button>
      </div>
    </section>
  </div>;
}
