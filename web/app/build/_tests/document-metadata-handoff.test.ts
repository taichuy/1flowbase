import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { expect, test, vi } from 'vitest';
import { motionDocument } from '../sign-in-motion-document';
import type { DocumentArtwork } from '../../src/features/auth/components/hero/document-motion';

test('the emitted opening hands its public request to React and reveals only the publisher filing', async () => {
  const page = await motionDocument(
    readFileSync('index.html', 'utf8'),
    process.cwd(),
    []
  );
  const doc = new DOMParser().parseFromString(page, 'text/html');
  const art = doc.querySelector<DocumentArtwork>('[data-hero-artwork]')!;
  const script = doc.querySelector('body script')!.textContent!;
  const filing = doc.querySelector<HTMLElement>('[data-opening-filing]')!;
  const metadata = { filing_html: '<a data-publisher="saved">Registered</a>' };
  let resolve!: (response: Response) => void;
  const flight = new Promise<Response>((done) => {
    resolve = done;
  });
  const fetch = vi.fn((url: string) =>
    url.endsWith('/api/public/system-metadata')
      ? flight
      : Promise.resolve(Response.json({ data: {} }))
  );
  const location = new URL('https://site.example/sign-in?filing_html=visitor');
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
  expect(filing.querySelector('[data-publisher="saved"]')?.textContent).toBe(
    'Registered'
  );
});
