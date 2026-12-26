import { usePage } from '@inertiajs/react';
import { renderHook } from '@testing-library/react';
import { describe, expect, it, vi } from 'vite-plus/test';

import { messages, useTranslation } from '../vendor/mcp-access/i18n';

// The package writes American English: a British spelling among its texts is a slip.
const BRITISH =
    /\b\w*(recognis|organis|authoris|normalis|colour|behaviour|favour|neighbour|licence|cancell(ed|ing)|centre)\w*/i;

function translationIn(locale: string, translations = {}) {
    vi.mocked(usePage).mockReturnValue({ props: { locale, translations } } as unknown as ReturnType<typeof usePage>);

    return renderHook(() => useTranslation()).result.current;
}

describe('the English texts', () => {
    it('use American spelling', () => {
        const british = Object.entries(messages.en).filter(([, text]) => BRITISH.test(text));

        expect(british).toEqual([]);
    });
});

describe('the translation', () => {
    it('takes the language of a locale written the way of Laravel or of BCP 47', () => {
        expect(translationIn('de_DE').locale).toBe('de');
        expect(translationIn('de-AT').locale).toBe('de');
        expect(translationIn('').locale).toBe('en');
    });

    it('replaces each placeholder by its whole name', () => {
        const { t } = translationIn('en', {
            'mcp-access': { tokens: { days: ':count days, :counter so far' } },
        });

        expect(t('mcp-access.tokens.days', { count: 3, counter: 1 })).toBe('3 days, 1 so far');
        expect(t('mcp-access.tokens.days', { counter: 1 })).toBe(':count days, 1 so far');
    });

    it('falls back to English for a language it has no texts in, whatever its name', () => {
        for (const locale of ['fr', 'constructor', 'toString', '__proto__']) {
            expect(translationIn(locale).t('mcp-access.tokens.days', { count: 3 })).toBe(
                messages.en['mcp-access.tokens.days'].replace(':count', '3'),
            );
        }
    });

    it('replaces only the placeholders it is given', () => {
        const { t } = translationIn('en', { 'mcp-access': { tokens: { days: ':count days, :constructor' } } });

        expect(t('mcp-access.tokens.days', { count: 3 })).toBe('3 days, :constructor');
    });

    it.each([
        ['by its whole key', { 'mcp-access.tokens.title': 'Our wording', 'Manage users': 'Manage the users' }],
        ['by groups', { 'mcp-access': { tokens: { title: 'Our wording' } }, 'Manage users': 'Manage the users' }],
    ])('prefers the texts of the application, shared %s', (_, translations) => {
        const { t, label } = translationIn('en', translations);

        expect(t('mcp-access.tokens.title')).toBe('Our wording');
        expect(label('Manage users')).toBe('Manage the users');
        // What the application has no text for stays the package's, and a label without a translation its English.
        expect(t('mcp-access.tokens.description')).toBe(messages.en['mcp-access.tokens.description']);
        expect(label('Keep notes')).toBe('Keep notes');
    });
});
