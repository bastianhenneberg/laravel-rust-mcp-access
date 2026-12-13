import { router, usePage } from '@inertiajs/react';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vite-plus/test';

import { type McpToken } from '@/wayfinder/pages';

import Tokens from '../../pages/vendor/mcp-access/Tokens';
import { type MessageKey, messages } from '../../vendor/mcp-access/i18n';
import { Ui } from '../ui';

const token: McpToken = {
    id: 1,
    name: 'Laptop',
    areas: [],
    access: 'read_write',
    expires_at: '2027-03-01T10:00:00Z',
    expired: false,
    last_used_at: null,
    last_client: null,
    connected: false,
    every_area: false,
    created_at: '2026-12-01T10:00:00Z',
    revoke: '/admin/mcp/tokens/1',
    holder: { name: 'Ada', href: '/users/2', kind: null },
};

const remove = vi.spyOn(router, 'delete');

describe.each(['de', 'en'])('Tokens (%s)', (locale) => {
    const t = (key: string) => messages[locale][`mcp-access.overview.${key}` as MessageKey];

    function show(revokeAll: string | null) {
        render(
            <Ui>
                <Tokens
                    tokens={[token]}
                    pages={{ current: 1, last: 1, total: 1, previous: null, next: null }}
                    query={{ holder: 'user:2', status: null, sort: 'last_used', direction: 'desc' }}
                    holders={[{ id: 'user:2', name: 'Ada' }]}
                    statuses={['connected', 'idle', 'expired']}
                    revoke_all={revokeAll}
                    holder_name="Ada"
                    log="/admin/mcp/actions"
                />
            </Ui>,
        );
    }

    beforeEach(() => {
        remove.mockClear();
        vi.mocked(usePage).mockReturnValue({
            url: '/admin/mcp/tokens',
            props: { locale },
        } as unknown as ReturnType<typeof usePage>);
    });

    it('shows the tokens with their filters and a link to the log', () => {
        show(null);

        expect(screen.getByRole('heading', { level: 1, name: t('tokens_title') })).toBeTruthy();
        expect(screen.getByRole('link', { name: t('actions_title') }).getAttribute('href')).toBe('/admin/mcp/actions');
        const holder = screen.getByRole('combobox', { name: t('holder') });
        expect(within(holder).getByRole('option', { name: 'Ada' }).getAttribute('value')).toBe('user:2');
        const status = screen.getByRole('combobox', { name: t('status') });
        expect(
            within(status)
                .getAllByRole('option')
                .map((option) => option.textContent),
        ).toEqual([t('statuses.connected'), t('statuses.idle'), t('statuses.expired')]);
        expect(screen.queryByRole('button', { name: t('revoke_all').replace(':name', 'Ada') })).toBeNull();
    });

    it('revokes every token of the holder after asking', async () => {
        show('/admin/mcp/holders/user/2/tokens');

        await userEvent.click(screen.getByRole('button', { name: t('revoke_all').replace(':name', 'Ada') }));
        expect(screen.getByRole('alertdialog', { name: t('revoke_all_title').replace(':name', 'Ada') })).toBeTruthy();
        await userEvent.click(screen.getByRole('button', { name: t('revoke_all_confirm') }));

        expect(remove).toHaveBeenCalledWith('/admin/mcp/holders/user/2/tokens', expect.anything());
    });
});
