// js-yaml ships no types; the build reads YAML with its one function.
declare module 'js-yaml' {
    export function load(text: string): unknown;
}
