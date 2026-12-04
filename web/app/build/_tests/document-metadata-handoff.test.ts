import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { expect, test, vi } from 'vitest';
import { motionDocument } from '../sign-in-motion-document';
import type { DocumentArtwork } from '../../src/features/auth/components/hero/document-motion';

test.each([
  ['zh', 'zh-Hans'],
  ['en', 'en-US']
])(
  'the emitted %s opening sets its language before metadata and hands only the publisher filing to React',
  async (language, expectedLang) => {
    const page = await motionDocument(
      readFileSync('index.html', 'utf8'),
      process.cwd(),
      []
    );
    const doc = new DOMParser().parseFromString(page, 'text/html');
    const art = doc.querySelector<DocumentArtwork>('[data-hero-artwork]')!;
    const script = doc.querySelector('body script')!.textContent!;
    const filing = doc.querySelector<HTMLElement>('[data-opening-filing]')!;
    const metadata = {
      filing_html: '<a data-publisher="saved" lang="fr">Enregistré</a>'
    };
    let resolve!: (response: Response) => void;
    const flight = new Promise<Response>((done) => {
      resolve = done;
    });
    const fetch = vi.fn((url: string) =>
      url.endsWith('/api/public/system-metadata')
        ? flight
        : Promise.resolve(Response.json({ data: {} }))
    );
    const location = new URL(
      `https://site.example/sign-in?language=${language}&filing_html=visitor`
    );
    const localStorage = { getItem: () => null };
    expect(doc.documentElement.lang).toBe('en');
    const canvas = art.querySelector('canvas')!;
    vi.spyOn(canvas, 'getContext').mockReturnValue(null);
    runInNewContext(script, {
      document: doc,
      window: { location, localStorage },
      localStorage,
      DOMException,
      location,
      fetch,
      URLSearchParams,
      URL,
      navigator: { languages: ['en'] }
    });
    expect(doc.documentElement.lang).toBe(expectedLang);
    expect(
      doc.querySelector('[role="status"]')?.getAttribute('aria-label')
    ).toBe('thinking');
    const status = doc.querySelector('[role="status"]')!;
    expect(status.closest('[lang]')?.getAttribute('lang')).toBe('en');
    expect(status.textContent).toContain('thinking');
    expect(doc.querySelector('.auth-sign-in-footer a')?.closest('[lang]')?.getAttribute('lang')).toBe('en');
    expect(fetch).toHaveBeenCalledWith(
      `${location.origin}/api/public/system-metadata`,
      expect.objectContaining({ credentials: 'omit' })
    );
    expect(art.metadataFlight).toBeDefined();
    expect(art.metadata).toBeUndefined();
    expect(filing.hidden).toBe(true);
    resolve(Response.json({ data: metadata }));
    expect(await art.metadataFlight).toEqual(metadata);
    expect(art.metadata).toEqual(metadata);
    expect(filing.hidden).toBe(false);
    expect(filing.closest('[lang]')).toBe(doc.documentElement);
    expect(filing.querySelector('[data-publisher]')?.getAttribute('lang')).toBe('fr');
    expect(filing.querySelector('[data-publisher="saved"]')?.textContent).toBe(
      'Enregistré'
    );
  }
);
