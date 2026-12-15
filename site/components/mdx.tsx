import defaultMdxComponents from 'fumadocs-ui/mdx';
import type { MDXComponents } from 'mdx/types';
import { Facts } from './facts';
import { FutexFork } from './scenes/futex-fork';
import { Installing } from './scenes/installing';
import { SystemMap } from './scenes/system-map';
import { Sequence } from './sequence';

export function getMDXComponents(components?: MDXComponents) {
  return {
    ...defaultMdxComponents,
    Facts,
    FutexFork,
    Installing,
    Sequence,
    SystemMap,
    ...components,
  } satisfies MDXComponents;
}

export const useMDXComponents = getMDXComponents;

declare global {
  type MDXProvidedComponents = ReturnType<typeof getMDXComponents>;
}
