import defaultMdxComponents from 'fumadocs-ui/mdx';
import type { MDXComponents } from 'mdx/types';
import { Facts } from './facts';
import { Sequence } from './sequence';

export function getMDXComponents(components?: MDXComponents) {
  return {
    ...defaultMdxComponents,
    Facts,
    Sequence,
    ...components,
  } satisfies MDXComponents;
}

export const useMDXComponents = getMDXComponents;

declare global {
  type MDXProvidedComponents = ReturnType<typeof getMDXComponents>;
}
