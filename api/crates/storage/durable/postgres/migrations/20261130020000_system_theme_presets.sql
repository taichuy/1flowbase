CREATE TABLE system_theme_presets (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    primary_color TEXT NOT NULL,
    accent_color TEXT NOT NULL,
    surface_tint_mode TEXT NOT NULL CHECK (surface_tint_mode IN ('auto', 'custom')),
    bg_page TEXT,
    button_style TEXT NOT NULL CHECK (button_style IN ('soft', 'solid')),
    is_active BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE UNIQUE INDEX system_theme_presets_single_active_idx
    ON system_theme_presets ((TRUE))
    WHERE is_active = TRUE;
