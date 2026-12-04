import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { StrictMode } from 'react';
import { render } from '@testing-library/react';
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vitest';
import { HeroAnimation } from '../../HeroAnimation';
import { HeroArtwork, HeroTagline } from '../HeroArtwork';
import {
  documentSceneId,
  discardDocumentScene,
  findDocumentArtwork,
  setDocumentBrand
} from '../document-motion';

// Vitest stubs CSS modules; supply the actual stylesheet for the SSR markup check.
vi.mock('../hero-artwork.css?inline', () => ({
  default: readFileSync(
    resolve(import.meta.dirname, '../hero-artwork.css'),
    'utf8'
  )
}));

function earlyScene() {
  const el = document.createElement('div');
  el.id = documentSceneId;
  el.innerHTML = renderToStaticMarkup(
    <div data-hero-artwork="">
      <HeroArtwork>
        <div data-opening-brand="" hidden>
          <HeroTagline slogan="" />
        </div>
      </HeroArtwork>
    </div>
  );
  document.body.append(el);
  const art = findDocumentArtwork()!;
  const stop = vi.fn();
  art.stopMotion = stop;
  return {
    art,
    stop,
    canvas: art.querySelector('canvas'),
    brand: art.querySelector<HTMLElement>('[data-opening-brand]')!
  };
}

test('route adoption preserves the existing simulation and title; cleanup stops it once, including StrictMode', async () => {
  const { art, stop, canvas, brand } = earlyScene();
  expect(brand.hidden).toBe(true);
  setDocumentBrand(art, 'already visible');
  const view = render(
    <StrictMode>
      <HeroAnimation hide_login_tagline={false} />
    </StrictMode>
  );
  expect(document.getElementById(documentSceneId)).toBeNull();
  expect(view.container.querySelector('canvas')).toBe(canvas);
  expect(view.container.querySelector('[data-opening-brand]')).toBe(brand);
  expect(brand.hidden).toBe(false);
  await Promise.resolve();
  expect(stop).not.toHaveBeenCalled();
  view.rerender(
    <StrictMode>
      <HeroAnimation hide_login_tagline />
    </StrictMode>
  );
  expect(brand.hidden).toBe(true);
  view.unmount();
  await Promise.resolve();
  expect(stop).toHaveBeenCalledTimes(1);
});

test('discarding the pending document for the authenticated app stops it and leaves no login UI', () => {
  const { stop } = earlyScene();
  discardDocumentScene();
  discardDocumentScene();
  expect(stop).toHaveBeenCalledTimes(1);
  expect(findDocumentArtwork()).toBeNull();
});

test('the first paint carries its non-interactive soft lights without hiding the brand', () => {
  const scene = document.createElement('div');
  scene.innerHTML = renderToStaticMarkup(
    <HeroArtwork>
      <HeroTagline title="Brand" slogan="Slogan" />
    </HeroArtwork>
  );
  const lights = [...scene.querySelectorAll('.hero-shape')];
  expect(lights).toHaveLength(3);
  expect(scene.querySelector('canvas')).toHaveAttribute('inert');
  for (const light of lights) {
    expect(light).toHaveAttribute('aria-hidden', 'true');
    expect(light).not.toHaveAttribute('style');
  }
  const brand = scene.querySelector('.hero-tagline')!;
  expect(brand.closest('[aria-hidden="true"]')).toBeNull();
  expect(brand).toHaveTextContent('BrandSlogan');
  const css = scene.querySelector('style')?.textContent ?? '';
  expect(css).toContain('radial-gradient');
  expect(css).not.toMatch(/\bblur\(/);
  expect(css).toContain('prefers-reduced-motion');
});
