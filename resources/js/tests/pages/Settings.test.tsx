import { router, usePage } from '@inertiajs/react';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vite-plus/test';

import Settings from '../../pages/vendor/mcp-access/Settings';
import { type MessageKey, messages } from '../../vendor/mcp-access/i18n';

const save = vi.spyOn(router, 'patch');

describe.each(['de', 'en'])('Settings (%s)', (locale) => {
    const t = (key: string) => messages[locale][`mcp-access.settings.${key}` as MessageKey];

    beforeEach(() => {
        save.mockClear();
        vi.mocked(usePage).mockReturnValue({
            url: '/admin/mcp/settings',
            props: { locale, translations: { Notes: 'Notizen / Notes' } },
        } as unknown as ReturnType<typeof usePage>);
        render(
            <Settings
                enabled
                areas={[
                    { name: 'notes', label: 'Notes', state: 'on' },
                    { name: 'admin', label: 'Administration', state: 'off' },
                ]}
                states={['on', 'read_only', 'off']}
                action="/admin/mcp/settings"
            />,
        );
    });

    it('shows the switch and every area with its state', () => {
        expect(screen.getByRole('heading', { level: 1, name: t('title') })).toBeTruthy();
        expect((screen.getByRole('switch', { name: t('enabled') }) as HTMLInputElement).checked).toBe(true);
        const notes = screen.getByRole('radiogroup', { name: 'Notizen / Notes' });
        expect((notes.querySelector('input[value="on"]') as HTMLInputElement).checked).toBe(true);
        expect(screen.getByRole('radiogroup', { name: 'Administration' })).toBeTruthy();
    });

    it('saves at once when MCP is switched off, without the areas', async () => {
        await userEvent.click(screen.getByRole('switch', { name: t('enabled') }));

        expect(save).toHaveBeenCalledWith(
            '/admin/mcp/settings',
            { enabled: false, enabled_seen: true },
            { preserveScroll: true },
        );
    });

    it('saves at once when an area is switched to reading only, without the other switches', async () => {
        await userEvent.click(screen.getAllByRole('radio', { name: t('states.read_only') })[0]);

        expect(save).toHaveBeenCalledWith(
            '/admin/mcp/settings',
            { areas: { notes: 'read_only' }, areas_seen: { notes: 'on' } },
            { preserveScroll: true },
        );
    });
});
