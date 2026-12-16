export interface SyntaxNode {
    parent: number
    kind: string
    label: string
    start: number
    end: number
    line: number
    arity?: number
}

export interface Snapshot {
    version: number
    nodes: SyntaxNode[]
    errors: number
}

// Only names accepted by the parser enter snippet syntax. Labels on literals
// and diagnostics may contain arbitrary user text and must never be interpolated.
export function generators(nodes: SyntaxNode[]) {
    const choices: { label: string; description: string; snippet: string }[] = []
    nodes.forEach((node, id) => {
        if (node.kind !== 'Union' && node.kind !== 'Protocol') return
        let module = ''
        for (let i = node.parent; i; i = nodes[i].parent) module = nodes[i].label + '.' + module
        const name = module + node.label
        const children = nodes.filter((child) => child.parent === id)
        const args = (arity = 0) => Array.from({ length: arity }, (_, i) => 'x' + (i + 1)).join(', ')
        const hole = (i: number, value: string) => '${' + i + ':' + value + '}'
        if (node.kind === 'Union') {
            const arms = children
                .filter((n) => n.kind === 'Constructor')
                .map((c, i) => {
                    const pattern = module + c.label + (c.arity ? '(' + args(c.arity) + ')' : '')
                    return '    (' + pattern + ') => ' + hole(i + 2, '()') + ','
                })
            choices.push({
                label: 'Match ' + name,
                description: arms.length + ' branches',
                snippet: [hole(1, 'visit' + node.label) + ' :: match {', ...arms, '}', '$0'].join('\n'),
            })
        } else {
            const methods = children
                .filter((n) => n.kind === 'Method')
                .map((m, i) => '    ' + m.label + ' :: (' + args(m.arity) + ') => ' + hole(i + 2, '()') + ';')
            choices.push({
                label: 'Implement ' + name,
                description: methods.length + ' methods',
                snippet: ['impl ' + name + '(' + hole(1, 'i32') + ') {', ...methods, '}', '$0'].join('\n'),
            })
        }
    })
    return choices
}
