/**
 * Settles when the wall's picture (static/wall.jpg, the ground of the desktop and of the sign-in screen)
 * is read and ready to be painted, or after three seconds if it never is. A page waits for it before it
 * draws anything: drawn sooner, it would show its dark ground for the moment the picture takes.
 */
export function wallReady(): Promise<void> {
  const picture = new Image();
  picture.src = "wall.jpg";
  const read = picture.decode().then(
    () => undefined,
    () => undefined,
  );
  return Promise.race([read, new Promise<void>((done) => setTimeout(done, 3000))]);
}
