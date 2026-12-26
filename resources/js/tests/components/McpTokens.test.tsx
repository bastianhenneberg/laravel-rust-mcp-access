import { router, usePage } from '@inertiajs/react';
import { cleanup, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import { type McpSection, McpTokenList, McpTokensSection } from '../../vendor/mcp-access/components/McpTokens';
import { type MessageKey, messages } from '../../vendor/mcp-access/i18n';
import { Ui } from '../ui';

const post = vi.spyOn(router, 'post');
const remove = vi.spyOn(router, 'delete');

const token = {
    name: 'Claude Code Laptop',
    areas: [
        { name: 'notes', label: 'Notes' },
        { name: 'contacts', label: 'Contacts' },
    ],
    access: 'read' as const,
    created_at: '2026-12-01T10:00:00Z',
    last_used_at: null,
    expires_at: '2027-03-01T10:00:00Z',
    expired: false,
    revoke: '/profile/mcp-tokens/7',
    id: 7,
    last_client: null,
    connected: false,
    every_area: false,
};

const mcp: McpSection = {
    tokens: [token],
    actions: [],
    areas: [
        { name: 'notes', label: 'Notes', preselected: true, closed: false },
        { name: 'admin', label: 'Administration', preselected: false, closed: false },
    ],
    lifetimes: [90, 30, 365],
    enabled: true,
    action: '/profile/mcp-tokens',
};

describe.each(['de', 'en'])('MCP tokens (%s)', (locale) => {
    const t = (key: string, replace: Record<string, string> = {}) =>
        Object.entries(replace).reduce(
            (text, [name, value]) => text.replaceAll(`:${name}`, value),
            messages[locale][`mcp-access.tokens.${key}` as MessageKey],
        );

    function renderSection(section: McpSection = mcp, flash: Record<string, unknown> = {}) {
        vi.mocked(usePage).mockReturnValue({
            props: { locale, errors: {}, translations: { Contacts: 'Kontakte' } },
            flash,
        } as unknown as ReturnType<typeof usePage>);
        render(<McpTokensSection mcp={section} />, { wrapper: Ui });

        return userEvent.setup();
    }

    it('lists the tokens with what they reach, in the application’s words, and says when there are none', () => {
        renderSection();

        expect(screen.getByText(token.name)).toBeTruthy();
        expect(screen.getByText(t('read_only'))).toBeTruthy();
        expect(screen.getByText('Notes')).toBeTruthy();
        expect(screen.getByText('Kontakte')).toBeTruthy();
        expect(screen.getByText(new RegExp(t('never_used')))).toBeTruthy();

        render(<McpTokenList tokens={[]} />, { wrapper: Ui });
        expect(screen.getByText(t('empty'))).toBeTruthy();
    });

    it('says that a token given every ability reaches all areas', () => {
        renderSection({ ...mcp, tokens: [{ ...token, areas: [], every_area: true }] });

        const row = screen.getByText(token.name).closest('tr') as HTMLElement;
        expect(within(row).getByText(t('every_area'))).toBeTruthy();
    });

    it('leaves out the revoking column where no token can be revoked', () => {
        render(<McpTokenList tokens={[{ ...token, revoke: null }]} />, { wrapper: Ui });
        expect(screen.queryByRole('columnheader', { name: t('columns.revoke') })).toBeNull();
        cleanup();

        render(<McpTokenList tokens={[token, { ...token, id: 2, revoke: null }]} />, { wrapper: Ui });
        expect(screen.getByRole('columnheader', { name: t('columns.revoke') })).toBeTruthy();
    });

    it('shows whose token it is, its client and that it is connected, and no revoking for whoever may only look', () => {
        renderSection();
        const connected = {
            ...token,
            id: 8,
            name: 'Desktop',
            last_used_at: new Date(Date.now() - 3 * 60_000).toISOString(),
            last_client: 'claude-code 2.1.0',
            connected: true,
            revoke: null,
            holder: { name: 'Ada Lovelace', href: '/administration/users/2/edit', kind: null },
        };
        render(<McpTokenList tokens={[connected]} />, { wrapper: Ui });

        const ago = new Intl.RelativeTimeFormat(locale, { numeric: 'auto' }).format(-3, 'minute');
        expect(screen.getByText(t('connected', { ago }))).toBeTruthy();
        expect(screen.getByText(new RegExp(t('last_client', { client: 'claude-code 2.1.0' })))).toBeTruthy();
        for (const link of screen.getAllByRole('link', { name: 'Ada Lovelace' })) {
            expect(link.getAttribute('href')).toBe(connected.holder.href);
        }
        expect(screen.queryByRole('button', { name: t('revoke_label', { name: 'Desktop' }) })).toBeNull();
        expect(screen.getByRole('button', { name: t('revoke_label', { name: token.name }) })).toBeTruthy();
    });

    it('lets every badge take a second line instead of cutting it off', () => {
        renderSection({ ...mcp, tokens: [] });
        const busy = {
            ...token,
            last_used_at: new Date().toISOString(),
            connected: true,
            expired: true,
            every_area: true,
            holder: { name: 'Import', href: null, kind: 'Service account' },
        };
        render(<McpTokenList tokens={[busy]} />, { wrapper: Ui });

        const ago = new Intl.RelativeTimeFormat(locale, { numeric: 'auto' }).format(0, 'minute');
        const texts = [
            t('connected', { ago }),
            t('expired'),
            t('read_only'),
            t('every_area'),
            'Service account',
            'Notes',
        ];
        for (const badge of texts.flatMap((text) => screen.getAllByText(text))) {
            expect(badge.className).toContain('whitespace-normal');
            expect(badge.className).toContain('h-auto');
        }
    });

    it('names another holder’s tokens as its page asks, and tells a service account apart', () => {
        vi.mocked(usePage).mockReturnValue({
            props: { locale, errors: {}, translations: {} },
            flash: {},
        } as unknown as ReturnType<typeof usePage>);
        render(<McpTokensSection mcp={mcp} title="Import tokens" description="Only for the import." />, {
            wrapper: Ui,
        });
        expect(screen.getByRole('heading', { name: 'Import tokens' })).toBeTruthy();
        expect(screen.getByText('Only for the import.')).toBeTruthy();

        const holder = { name: 'Import', href: '/administration/service-accounts/1/edit', kind: 'Service account' };
        render(<McpTokenList tokens={[{ ...token, id: 9, holder }]} />, { wrapper: Ui });
        // In its own column from `sm` on, and under the token's name on a phone.
        const named = screen.getAllByRole('link', { name: 'Import' });
        expect(named).toHaveLength(2);
        expect(named.map((link) => Boolean(link.closest('.sm\\:hidden')))).toEqual([false, true]);
        expect(screen.getAllByText('Service account')).toHaveLength(2);
    });

    it('makes a token with the usual areas ticked and the others only on request, after the password', async () => {
        const user = renderSection();

        await user.click(screen.getByRole('button', { name: t('new') }));
        const dialog = screen.getByRole('dialog', { name: t('create_title') });
        const create = within(dialog).getByRole('button', { name: t('create') }) as HTMLButtonElement;

        expect((within(dialog).getByLabelText('Notes') as HTMLInputElement).checked).toBe(true);
        expect((within(dialog).getByLabelText('Administration') as HTMLInputElement).checked).toBe(false);
        expect(within(dialog).getByText(t('opt_in_hint'))).toBeTruthy();
        expect(create.disabled).toBe(true);

        await user.type(within(dialog).getByLabelText(t('name')), 'Laptop');
        await user.click(within(dialog).getByLabelText('Administration'));
        await user.click(within(dialog).getByLabelText(t('days', { count: '30' })));
        await user.click(within(dialog).getByLabelText(t('read_only')));
        await user.type(within(dialog).getByLabelText(t('password')), 'geheim');
        await user.click(create);

        expect(post).toHaveBeenCalledWith(
            mcp.action,
            {
                name: 'Laptop',
                expires_in_days: 30,
                access: 'read',
                areas: ['notes', 'admin'],
                current_password: 'geheim',
            },
            expect.anything(),
        );
    });

    it('brings what a refusal says into view, however far above the button it stands', async () => {
        const scrolled = vi.spyOn(Element.prototype, 'scrollIntoView').mockImplementation(() => undefined);
        const limit = 'Too many new tokens. Try again in 5 minutes.';
        const refuse: typeof router.post = (_url, _data, options) => options?.onError?.({ name: limit });
        post.mockImplementationOnce(refuse).mockImplementationOnce(refuse);
        const user = renderSection();

        await user.click(screen.getByRole('button', { name: t('new') }));
        const dialog = screen.getByRole('dialog', { name: t('create_title') });
        await user.type(within(dialog).getByLabelText(t('name')), 'Laptop');
        await user.type(within(dialog).getByLabelText(t('password')), 'geheim');
        await user.click(within(dialog).getByRole('button', { name: t('create') }));

        const message = within(dialog).getByText(limit);
        expect(scrolled).toHaveBeenCalledTimes(1);
        expect(scrolled.mock.contexts[0]).toBe(message);
        expect((within(dialog).getByLabelText(t('password')) as HTMLInputElement).value).toBe('');

        // Refused again for the same reason, it comes into view again.
        await user.type(within(dialog).getByLabelText(t('password')), 'geheim');
        await user.click(within(dialog).getByRole('button', { name: t('create') }));
        expect(scrolled).toHaveBeenCalledTimes(2);
        scrolled.mockRestore();
    });

    it('scrolls the fields of a dialog taller than the window and keeps its buttons in sight', async () => {
        const user = renderSection();

        await user.click(screen.getByRole('button', { name: t('new') }));
        const dialog = screen.getByRole('dialog', { name: t('create_title') });
        const fields = within(dialog).getByLabelText(t('name')).closest('.overflow-y-auto') as HTMLElement;

        expect(dialog.className).toContain('max-h-[calc(100dvh-2rem)]');
        expect(within(fields).getByLabelText(t('password'))).toBeTruthy();
        expect(within(fields).queryByRole('button', { name: t('create') })).toBeNull();
        expect(within(fields).queryByRole('button', { name: t('cancel') })).toBeNull();
        expect(within(dialog).getByRole('button', { name: t('create') })).toBeTruthy();
    });

    it('offers an area switched off for now unticked and not to be ticked', async () => {
        const user = renderSection({
            ...mcp,
            areas: [
                { name: 'notes', label: 'Notes', preselected: true, closed: true },
                { name: 'admin', label: 'Administration', preselected: false, closed: false },
            ],
        });

        await user.click(screen.getByRole('button', { name: t('new') }));
        const dialog = screen.getByRole('dialog', { name: t('create_title') });
        const notes = within(dialog).getByLabelText('Notes') as HTMLInputElement;

        expect(notes.checked).toBe(false);
        expect(notes.disabled).toBe(true);
        expect(within(dialog).getByText(t('area_closed'))).toBeTruthy();
    });

    it('says why there is no new token for who may give it no area', () => {
        renderSection({ ...mcp, areas: [] });

        expect(screen.getByText(t('no_areas'))).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('new') })).toBeNull();

        cleanup();
        renderSection();
        expect(screen.queryByText(t('no_areas'))).toBeNull();
        expect(screen.getByRole('button', { name: t('new') })).toBeTruthy();
    });

    it('says the tokens rest and offers no new one while MCP is switched off', () => {
        renderSection({ ...mcp, enabled: false });

        expect(screen.getByText(t('switched_off'))).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('new') })).toBeNull();
        expect(screen.getByText(token.name)).toBeTruthy();
    });

    it('shows a new token once, with the command that connects a client, until its owner has it', async () => {
        const plain = 'cm_7_abcdefghijklmnopqrstuvwxyz0123456789ABCD';
        const command = `claude mcp add --transport http app https://app.test/mcp --header "Authorization: Bearer ${plain}"`;
        const user = renderSection(mcp, { mcp_token: { name: token.name, plain, command } });

        expect(screen.getByText(t('shown_title', { name: token.name }))).toBeTruthy();
        expect(screen.getByText(plain)).toBeTruthy();
        expect(screen.getByText(command)).toBeTruthy();
        expect(screen.getByRole('button', { name: t('copy_command') })).toBeTruthy();

        await user.click(screen.getByRole('button', { name: t('done') }));

        expect(screen.queryByText(plain)).toBeNull();
    });

    it('says a copy is done only when the browser took it', async () => {
        const plain = 'cm_7_abcdefghijklmnopqrstuvwxyz0123456789ABCD';
        const user = renderSection(mcp, { mcp_token: { name: token.name, plain, command: 'claude mcp add' } });
        const copy = screen.getByRole('button', { name: t('copy') });

        await user.click(copy);
        expect(copy.textContent).toBe(t('copied'));

        vi.spyOn(navigator.clipboard, 'writeText').mockRejectedValueOnce(new DOMException('Denied', 'NotAllowedError'));
        await user.click(copy);
        expect(copy.textContent).toBe(t('copy'));
    });

    it('revokes a token only once confirmed', async () => {
        const user = renderSection();

        await user.click(screen.getByRole('button', { name: t('revoke_label', { name: token.name }) }));
        const dialog = screen.getByRole('alertdialog', { name: t('revoke_title', { name: token.name }) });
        expect(remove).not.toHaveBeenCalled();

        await user.click(within(dialog).getByRole('button', { name: t('revoke') }));

        expect(remove).toHaveBeenCalledWith(token.revoke, expect.anything());
    });
});
