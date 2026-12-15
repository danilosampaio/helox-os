import Link from 'next/link';

export default function HomePage() {
  return (
    <main className="flex flex-1 flex-col items-center justify-center gap-6 px-6 text-center">
      <h1 className="text-4xl font-semibold tracking-tight">Helox OS</h1>
      <p className="max-w-xl text-fd-muted-foreground">
        Redox OS with a desktop made of web pages, Firefox, and what it took to run on a real PC.
      </p>
      <div className="flex gap-3">
        <Link href="/docs" className="rounded-md bg-fd-primary px-4 py-2 text-sm font-medium text-fd-primary-foreground">
          Documentation
        </Link>
        <a href="https://github.com/danilosampaio/helox-os" className="rounded-md border px-4 py-2 text-sm font-medium">
          GitHub
        </a>
      </div>
    </main>
  );
}
