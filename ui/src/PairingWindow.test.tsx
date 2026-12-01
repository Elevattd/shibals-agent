import { act, fireEvent, render, screen } from '@testing-library/react';
import type { LinkStatus, LinkStatusSource } from './linkStatus';
import { PairingWindow } from './PairingWindow';

const WAITING: LinkStatus = {
  state: 'waiting-confirmation',
  userCode: 'K7Q-4MZ',
  deviceName: 'PC-DE-JUAN',
};

/** Fuente falsa: el test decide qué contesta y cuándo llegan eventos. */
function fakeSource(initial: Promise<LinkStatus>, openPairingPage = () => Promise.resolve()) {
  const listeners = new Set<(status: LinkStatus) => void>();
  const opened = vi.fn(openPairingPage);
  const source: LinkStatusSource = {
    current: () => initial,
    subscribe: (onChange) => {
      listeners.add(onChange);
      return Promise.resolve(() => listeners.delete(onChange));
    },
    openPairingPage: opened,
  };
  const emit = (status: LinkStatus) => {
    act(() => {
      listeners.forEach((listener) => {
        listener(status);
      });
    });
  };
  return { source, emit, listeners, opened };
}

describe('PairingWindow', () => {
  it('muestra un skeleton mientras carga el estado', () => {
    const { source } = fakeSource(new Promise(() => undefined));

    render(<PairingWindow source={source} />);

    expect(screen.getByLabelText('Pidiendo un código')).toHaveAttribute('aria-busy', 'true');
  });

  it('muestra el código grande y el nombre de la PC', async () => {
    const { source } = fakeSource(Promise.resolve(WAITING));

    render(<PairingWindow source={source} />);

    expect(await screen.findByLabelText('Código de vinculación')).toHaveTextContent('K7Q-4MZ');
    expect(screen.getByText(/¿Vincular la PC PC-DE-JUAN\?/)).toBeInTheDocument();
  });

  it('el botón abre la web', async () => {
    const { source, opened } = fakeSource(Promise.resolve(WAITING));
    render(<PairingWindow source={source} />);

    fireEvent.click(await screen.findByRole('button', { name: 'Abrir en el navegador' }));

    expect(opened).toHaveBeenCalledTimes(1);
  });

  it('avisa si no pudo abrir el navegador', async () => {
    const { source } = fakeSource(Promise.resolve(WAITING), () => Promise.reject(new Error('x')));
    render(<PairingWindow source={source} />);

    fireEvent.click(await screen.findByRole('button', { name: 'Abrir en el navegador' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('No se pudo abrir el navegador');
  });

  it('pide otro código sin esconder la ventana: vuelve al skeleton y muestra el nuevo', async () => {
    const { source, emit } = fakeSource(Promise.resolve(WAITING));
    render(<PairingWindow source={source} />);
    await screen.findByText('K7Q-4MZ');

    emit({ state: 'requesting-code', userCode: null, deviceName: 'PC-DE-JUAN' });
    expect(screen.getByLabelText('Pidiendo un código')).toBeInTheDocument();
    emit({ ...WAITING, userCode: 'ABC-234' });

    expect(screen.getByLabelText('Código de vinculación')).toHaveTextContent('ABC-234');
  });

  it('al vincularse dice a qué PC quedó vinculada', async () => {
    const { source, emit } = fakeSource(Promise.resolve(WAITING));
    render(<PairingWindow source={source} />);
    await screen.findByText('K7Q-4MZ');

    emit({ state: 'connected', userCode: null, deviceName: 'PC-DE-JUAN' });

    expect(screen.getByText(/Vinculada a/)).toHaveTextContent('Vinculada a PC-DE-JUAN');
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
  });

  it('sin conexión avisa que se reintenta solo', async () => {
    const { source } = fakeSource(
      Promise.resolve({ state: 'disconnected', userCode: null, deviceName: 'PC' }),
    );

    render(<PairingWindow source={source} />);

    expect(await screen.findByText(/Se reintenta solo/)).toBeInTheDocument();
  });

  it('sin dirección de server válida lo dice', async () => {
    const { source } = fakeSource(
      Promise.resolve({ state: 'off', userCode: null, deviceName: 'PC' }),
    );

    render(<PairingWindow source={source} />);

    expect(await screen.findByRole('alert')).toHaveTextContent('SHIBALS_SERVER_URL');
  });

  it('avisa si no pudo leer el estado', async () => {
    const { source } = fakeSource(Promise.reject(new Error('sin tauri')));

    render(<PairingWindow source={source} />);

    expect(await screen.findByRole('alert')).toHaveTextContent('No se pudo leer el estado');
  });

  it('deja de escuchar al cerrarse', async () => {
    const { source, listeners } = fakeSource(Promise.resolve(WAITING));
    const { unmount } = render(<PairingWindow source={source} />);
    await screen.findByText('K7Q-4MZ');

    unmount();

    expect(listeners.size).toBe(0);
  });
});
