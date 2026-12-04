import React, { type PropsWithChildren } from 'react';
// The pre-runtime sign-in document must carry the same CSS as the live fallback.
import artworkCss from './hero-artwork.css?inline';

export function HeroTagline({
  title = '1flowbase',
  slogan
}: {
  title?: string;
  slogan: string;
}) {
  return (
    <div className="hero-text-block">
      <div className="hero-tagline" aria-label="brand name and slogan">
        <div className="hero-text-line hero-title-line">{title}</div>
        <div className="hero-text-line hero-slogan-line">{slogan}</div>
      </div>
    </div>
  );
}

export function HeroArtwork({ children }: PropsWithChildren) {
  return (
    <>
      <canvas className="auth-hero-canvas" aria-hidden="true" />
      <div className="auth-sign-in-hero">
        <div className="hero-shape shape-1" aria-hidden="true" />
        <div className="hero-shape shape-2" aria-hidden="true" />
        <div className="hero-shape shape-3" aria-hidden="true" />
        {children}
        <style>{artworkCss}</style>
      </div>
    </>
  );
}
