/**
 * The WSL Harbor anchor logo — the same artwork as the app, window, tray
 * and installer icons (public/logo.svg). Every in-UI logo must use this
 * component so the inherited upstream logo can never creep back in.
 *
 * Copyright (C) 2026 Abdullah (aboudeif) and WSL Harbor contributors.
 * Licensed under GPL-3.0-only; see the LICENSE file at the repo root.
 */
import { APP_BRAND } from "../constants/brand";

export function HarborLogo({
  size = 33,
  className = "",
}: {
  size?: number;
  className?: string;
}) {
  return (
    <img
      src={APP_BRAND.logoPath}
      alt=""
      aria-hidden="true"
      width={size}
      height={size}
      data-testid="harbor-logo"
      className={`shrink-0 rounded-lg drop-shadow-lg ${className}`}
    />
  );
}
