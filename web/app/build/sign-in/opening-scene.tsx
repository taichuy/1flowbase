import { AnonymousLoadingState } from '../../src/features/auth/components/anonymous-loading/AnonymousLoadingView.tsx';
import { SignInPanel } from '../../src/features/auth/components/hero/SignInPanel.tsx';
import en from '../../src/features/auth/i18n/en_US.json' with { type: 'json' };
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import {
  HeroArtwork,
  HeroTagline
} from '../../src/features/auth/components/hero/HeroArtwork.tsx';
import { documentSceneId } from '../../src/features/auth/components/hero/document-motion.ts';

export function renderOpeningScene() {
  return renderToStaticMarkup(
    <div id={documentSceneId}>
      <div className="auth-sign-in-page">
        <div data-hero-artwork="" style={{ display: 'contents' }}>
          <HeroArtwork>
            <div data-opening-brand="" hidden>
              <HeroTagline slogan="" />
            </div>
          </HeroArtwork>
        </div>
        <SignInPanel footer={en.sign_in.footer} openingFooterHidden>
          <AnonymousLoadingState compact />
        </SignInPanel>
      </div>
    </div>
  );
}
