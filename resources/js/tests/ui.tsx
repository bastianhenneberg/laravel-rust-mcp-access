import { type ReactNode } from 'react';

import { type McpTableProps, McpAccessUi } from '../vendor/mcp-access/ui';

// A plain table in place of the application's: the tests check the package's components, not how an
// application draws its lists.
function DataTable<T extends object>({ label, columns, rows, rowKey, empty, filters, actions }: McpTableProps<T>) {
    return (
        <>
            {filters?.map((filter) => (
                <label key={filter.name}>
                    {filter.label}
                    {filter.kind === 'select' ? (
                        <select name={filter.name}>
                            {filter.options.map((option) => (
                                <option key={option.value} value={option.value}>
                                    {option.label}
                                </option>
                            ))}
                        </select>
                    ) : (
                        <input type="date" name={filter.name} />
                    )}
                </label>
            ))}
            {actions}
            <table aria-label={label}>
                <thead>
                    <tr>
                        {columns.map((column) => (
                            <th key={column.id} data-show-from={column.showFrom}>
                                {column.header}
                            </th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {rows.length === 0 ? (
                        <tr>
                            <td>{empty}</td>
                        </tr>
                    ) : (
                        rows.map((row) => (
                            <tr key={rowKey(row)}>
                                {columns.map((column) => (
                                    <td key={column.id}>{column.cell(row)}</td>
                                ))}
                            </tr>
                        ))
                    )}
                </tbody>
            </table>
        </>
    );
}

export function Ui({ children }: { children: ReactNode }) {
    return <McpAccessUi DataTable={DataTable}>{children}</McpAccessUi>;
}
