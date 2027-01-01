import { router, usePage } from '@inertiajs/react';
import { act, cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vite-plus/test';

import Settings from '../../pages/vendor/mcp-access/Settings';
import { type MessageKey, messages } from '../../vendor/mcp-access/i18n';
import { McpAccessUi } from '../../vendor/mcp-access/ui';

const save = vi.spyOn(router, 'patch');
const page = (
    <Settings
        enabled
        areas={[
            { name: 'notes', label: 'Notes', state: 'on' },
            { name: 'admin', label: 'Administration', state: 'off' },
        ]}
        states={['on', 'read_only', 'off']}
        action="/admin/mcp/settings"
    />
);

/** The server refuses the last change, as it does one that opens something before it is confirmed. */
function refuse(message: string) {
    act(() => save.mock.lastCall?.[2]?.onError?.({ password: message }));
}

/** A visit starts, such as the one that confirms who one is; a partial one reloads only what `only` names. */
function visitStarts(only: string[] = []) {
    act(() => {
        document.dispatchEvent(new CustomEvent('inertia:start', { detail: { visit: { only } } }));
    });
}

describe.each(['de', 'en'])('Settings (%s)', (locale) => {
    const t = (key: string) => messages[locale][`mcp-access.settings.${key}` as MessageKey];

    beforeEach(() => {
        save.mockClear();
        vi.mocked(usePage).mockReturnValue({
            url: '/admin/mcp/settings',
            props: { locale, translations: { Notes: 'Notizen / Notes' } },
        } as unknown as ReturnType<typeof usePage>);
        render(page);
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
            expect.objectContaining({ preserveScroll: true }),
        );
    });

    it('saves at once when an area is switched to reading only, without the other switches', async () => {
        await userEvent.click(screen.getAllByRole('radio', { name: t('states.read_only') })[0]);

        expect(save).toHaveBeenCalledWith(
            '/admin/mcp/settings',
            { areas: { notes: 'read_only' }, areas_seen: { notes: 'on' } },
            expect.objectContaining({ preserveScroll: true }),
        );
    });

    it('says at the switch why the server refused it, until the page visits again', async () => {
        const administration = screen.getByRole('radiogroup', { name: 'Administration' }).closest('li');
        await userEvent.click(screen.getAllByRole('radio', { name: t('states.on') })[1]);
        refuse('Confirm your password first.');

        expect(screen.getByRole('alert').textContent).toBe('Confirm your password first.');
        expect(administration?.contains(screen.getByRole('alert'))).toBe(true);

        visitStarts(['notifications']);
        expect(screen.getByRole('alert')).toBeTruthy();

        visitStarts();
        expect(screen.queryByRole('alert')).toBeNull();
    });

    it('says it at the switch for MCP as a whole, too', async () => {
        await userEvent.click(screen.getByRole('switch', { name: t('enabled') }));
        refuse('Confirm your password first.');

        expect(screen.getByRole('alert').closest('li')).toBeNull();
    });

    it("shows the application's confirmation above the switches, where it has one", () => {
        expect(screen.queryByText('Confirm it is you')).toBeNull();
        cleanup();

        render(
            <McpAccessUi DataTable={() => null} Confirmation={() => <p>Confirm it is you</p>}>
                {page}
            </McpAccessUi>,
        );

        const confirmation = screen.getByText('Confirm it is you');
        const position = confirmation.compareDocumentPosition(screen.getByRole('switch', { name: t('enabled') }));
        expect(position).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    });
});
