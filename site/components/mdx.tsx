import defaultMdxComponents from 'fumadocs-ui/mdx';
import type { MDXComponents } from 'mdx/types';
import { Facts } from './facts';
import { Booting } from './scenes/booting';
import { FutexFork } from './scenes/futex-fork';
import { Installing } from './scenes/installing';
import { Request } from './scenes/request';
import { SystemMap } from './scenes/system-map';
import { Sequence } from './sequence';

export function getMDXComponents(components?: MDXComponents) {
  return {
    ...defaultMdxComponents,
    Booting,
    Facts,
    FutexFork,
    Installing,
    Request,
    Sequence,
    SystemMap,
    ...components,
  } satisfies MDXComponents;
}

export const useMDXComponents = getMDXComponents;

declare global {
  type MDXProvidedComponents = ReturnType<typeof getMDXComponents>;
}
