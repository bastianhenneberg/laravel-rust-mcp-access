import { usePage } from '@inertiajs/react';
import { render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vite-plus/test';

import Actions from '../../pages/vendor/mcp-access/Actions';
import { type MessageKey, messages } from '../../vendor/mcp-access/i18n';
import { Ui } from '../ui';

describe.each(['de', 'en'])('Actions (%s)', (locale) => {
    const t = (key: string) => messages[locale][`mcp-access.overview.${key}` as MessageKey];

    function show(holder: string | null) {
        render(
            <Ui>
                <Actions
                    actions={[
                        {
                            id: 1,
                            created_at: '2026-12-01T10:00:00Z',
                            holder: 'Ada',
                            holder_href: '/users/2',
                            holder_kind: null,
                            via_browser: false,
                            by: null,
                            token: 'Laptop',
                            agent: null,
                            session: null,
                            tool: 'notes_add',
                            arguments: {},
                            outcome: 'done',
                        },
                    ]}
                    pages={{ current: 1, last: 1, total: 1, previous: null, next: null }}
                    query={{
                        holder,
                        token: null,
                        tool: null,
                        outcome: null,
                        from: null,
                        to: null,
                        sort: 'created',
                        direction: 'desc',
                    }}
                    holders={[{ id: 'user:2', name: 'Ada' }]}
                    tokens={holder ? [{ id: 7, name: 'Laptop' }] : []}
                    tools={['notes_add']}
                    outcomes={['done', 'invalid', 'denied', 'failed']}
                    token_list="/admin/mcp/tokens"
                />
            </Ui>,
        );
    }

    beforeEach(() => {
        vi.mocked(usePage).mockReturnValue({
            url: '/admin/mcp/actions',
            props: { locale },
        } as unknown as ReturnType<typeof usePage>);
    });

    it('shows the log with its filters and a link to the tokens', () => {
        show(null);

        expect(screen.getByRole('heading', { level: 1, name: t('actions_title') })).toBeTruthy();
        expect(screen.getByRole('link', { name: t('tokens_title') }).getAttribute('href')).toBe('/admin/mcp/tokens');
        expect(screen.getByRole('cell', { name: 'Ada' })).toBeTruthy();
        const outcome = screen.getByRole('combobox', { name: t('outcome') });
        expect(within(outcome).getAllByRole('option')).toHaveLength(4);
        expect(screen.getByLabelText(t('from'))).toBeTruthy();
        expect(screen.getByLabelText(t('to'))).toBeTruthy();
        expect(screen.queryByRole('combobox', { name: t('token') })).toBeNull();
    });

    it('offers the tokens of the holder filtered by', () => {
        show('user:2');

        const token = screen.getByRole('combobox', { name: t('token') });
        expect(within(token).getByRole('option', { name: 'Laptop' }).getAttribute('value')).toBe('7');
    });
});
