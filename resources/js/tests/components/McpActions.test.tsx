import { usePage } from '@inertiajs/react';
import { render, screen } from '@testing-library/react';
import { type ReactElement } from 'react';
import { describe, expect, it, vi } from 'vite-plus/test';

import { type McpActionEntry } from '@/wayfinder/pages';

import { McpActionLog, McpActionsSection } from '../../vendor/mcp-access/components/McpActions';
import { type MessageKey, messages } from '../../vendor/mcp-access/i18n';
import { Ui } from '../ui';

const done: McpActionEntry = {
    id: 1,
    created_at: '2026-12-04T09:30:00Z',
    holder: 'Ada Lovelace',
    holder_href: '/administration/users/2/edit',
    holder_kind: null,
    via_browser: false,
    by: null,
    token: 'Laptop',
    agent: null,
    session: null,
    tool: 'users_update',
    arguments: { name: 'Nora', password: '[removed]' },
    outcome: 'done',
};
const denied: McpActionEntry = {
    ...done,
    id: 2,
    holder: 'Gone Account',
    holder_href: null,
    tool: 'roles_create',
    arguments: {},
    outcome: 'denied',
};

describe.each(['de', 'en'])('MCP actions (%s)', (locale) => {
    const t = (key: string, replace: Record<string, string> = {}) =>
        Object.entries(replace).reduce(
            (text, [name, value]) => text.replaceAll(`:${name}`, value),
            messages[locale][`mcp-access.actions.${key}` as MessageKey],
        );

    function renderIn(element: ReactElement) {
        vi.mocked(usePage).mockReturnValue({
            props: { locale, errors: {}, translations: {} },
            flash: {},
        } as unknown as ReturnType<typeof usePage>);
        return render(element, { wrapper: Ui });
    }

    it('lists the own actions on the profile with their outcome, token and what was given', () => {
        renderIn(<McpActionsSection actions={[done, denied]} />);

        expect(screen.getByRole('heading', { name: t('title') })).toBeTruthy();
        // Whole, and on a narrow screen broken only after a word.
        expect(screen.getByText('users_update').querySelector('wbr')).toBeTruthy();
        expect(screen.getByText(t('outcomes.done'))).toBeTruthy();
        expect(screen.getByText(t('outcomes.denied'))).toBeTruthy();
        expect(screen.getByRole('columnheader', { name: t('columns.through') })).toBeTruthy();
        expect(screen.getAllByText('Laptop').length).toBe(2);
        expect(screen.getByText('name: "Nora", password: "[removed]"')).toBeTruthy();
        expect(screen.queryByText(/Ada Lovelace/)).toBeNull();
    });

    it('shows arguments that are no object as their JSON', () => {
        renderIn(<McpActionsSection actions={[{ ...done, arguments: ['Nora', 2] }]} />);

        expect(screen.getByText('["Nora",2]')).toBeTruthy();
    });

    it('tells a service account apart and what a person did to it in the browser', () => {
        const browser: McpActionEntry = {
            ...done,
            id: 3,
            holder: 'Import',
            holder_kind: 'Service account',
            via_browser: true,
            token: '',
            tool: 'service_accounts_update',
        };
        const { unmount } = renderIn(<McpActionLog actions={[browser]} holders />);

        expect(screen.getAllByText('Service account').length).toBe(2);
        expect(screen.getByText(t('via_browser'))).toBeTruthy();
        unmount();

        // And by whom, when the log says so.
        renderIn(<McpActionLog actions={[{ ...browser, by: 'Olga' }]} holders />);
        expect(screen.getByText(t('via_browser_by', { name: 'Olga' }))).toBeTruthy();
    });

    it('names the agent and its session where a token would be, and a suggestion as suggested', () => {
        const agent: McpActionEntry = { ...done, id: 4, token: '', agent: 'job:42', session: 'support' };
        const suggested: McpActionEntry = { ...agent, id: 5, agent: 'order:7', session: null, outcome: 'suggested' };
        renderIn(<McpActionLog actions={[agent, suggested]} holders />);

        expect(screen.getByText(t('outcomes.suggested'))).toBeTruthy();
        expect(screen.getByRole('columnheader', { name: t('columns.through') })).toBeTruthy();
        // That column is hidden on a narrow screen, where a badge beside the tool says the same.
        for (const through of [
            t('via_agent_in', { principal: 'job:42', session: 'support' }),
            t('via_agent', { principal: 'order:7' }),
        ]) {
            const shown = screen.getAllByText(through);
            expect(shown.length).toBe(2);
            expect(shown.filter((badge) => badge.classList.contains('md:hidden')).length).toBe(1);
        }
    });

    it('lets the badge grow to as many lines as a long name takes, broken anywhere', () => {
        const principal = `person:${'maximiliane.mustermann'.repeat(12)}`;
        const session = 'Rückfrage zur Rechnung vom Dezember';
        renderIn(<McpActionLog actions={[{ ...done, id: 6, token: '', agent: principal, session }]} holders />);

        const badge = screen
            .getAllByText(t('via_agent_in', { principal, session }))
            .find((shown) => shown.classList.contains('md:hidden'));
        // A badge is one line high and cuts off the rest; a name without a place to break would widen the table.
        expect(badge?.classList.contains('h-auto')).toBe(true);
        expect(badge?.classList.contains('whitespace-normal')).toBe(true);
        expect(badge?.classList.contains('wrap-anywhere')).toBe(true);
    });

    it.each(['done', 'suggested', 'invalid', 'denied', 'failed'] as const)(
        'lets the outcome “%s” and the kind of account take a second line instead of cutting them off',
        (outcome) => {
            renderIn(<McpActionLog actions={[{ ...done, holder_kind: 'Service account', outcome }]} holders />);

            for (const badge of [
                screen.getByText(t(`outcomes.${outcome}`)),
                ...screen.getAllByText('Service account'),
            ]) {
                expect(badge.classList.contains('h-auto')).toBe(true);
                expect(badge.classList.contains('whitespace-normal')).toBe(true);
            }
        },
    );

    it('marks no call with a token as an agent’s', () => {
        const { container } = renderIn(<McpActionLog actions={[done, denied]} holders />);

        expect(container.querySelector('.md\\:hidden')).toBeNull();
    });

    it('names whose token it was among everyone’s, linking those still there', () => {
        renderIn(<McpActionLog actions={[done, denied]} holders />);

        // In a column of its own, and above the tool where a phone hides that column.
        expect(screen.getByRole('columnheader', { name: t('columns.holder') }).dataset.showFrom).toBe('sm');
        const links = screen.getAllByRole('link', { name: 'Ada Lovelace' });
        expect(links.map((link) => link.getAttribute('href'))).toEqual([done.holder_href, done.holder_href]);
        expect(links.filter((link) => link.closest('.sm\\:hidden')).length).toBe(1);
        expect(screen.getAllByText(/Gone Account/).length).toBe(2);
        expect(screen.queryByRole('link', { name: 'Gone Account' })).toBeNull();
    });

    it('says when there is nothing yet', () => {
        renderIn(<McpActionLog actions={[]} />);

        expect(screen.getByText(t('empty'))).toBeTruthy();
    });
});
