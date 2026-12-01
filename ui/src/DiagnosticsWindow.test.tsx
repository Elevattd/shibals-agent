import { act, render, screen } from '@testing-library/react';
import type { AgentStatus, AgentStatusSource } from './agentStatus';
import { DiagnosticsWindow } from './DiagnosticsWindow';

/** Fuente falsa: el test decide cuándo contesta la lectura y cuándo llegan eventos. */
function fakeSource(initial: Promise<AgentStatus>) {
  const listeners = new Set<(status: AgentStatus) => void>();
  const source: AgentStatusSource = {
    current: () => initial,
    subscribe: (onChange) => {
      listeners.add(onChange);
      return Promise.resolve(() => listeners.delete(onChange));
    },
  };
  const emit = (status: AgentStatus) => {
    act(() => {
      listeners.forEach((listener) => {
        listener(status);
      });
    });
  };
  return { source, emit, listeners };
}

describe('DiagnosticsWindow', () => {
  it('muestra un skeleton mientras carga el estado', () => {
    const { source } = fakeSource(new Promise(() => undefined));

    render(<DiagnosticsWindow source={source} />);

    expect(screen.getByLabelText('Cargando el estado')).toHaveAttribute('aria-busy', 'true');
  });

  it('muestra el modo y la fase actuales', async () => {
    const { source } = fakeSource(Promise.resolve({ mode: 'attentive', phase: 'Lobby' }));

    render(<DiagnosticsWindow source={source} />);

    expect(await screen.findByText('Conectado al cliente')).toBeInTheDocument();
    expect(screen.getByText('Lobby')).toBeInTheDocument();
  });

  it('sin cliente muestra un guion en la fase', async () => {
    const { source } = fakeSource(Promise.resolve({ mode: 'waiting', phase: null }));

    render(<DiagnosticsWindow source={source} />);

    expect(await screen.findByText('Esperando el cliente de LoL')).toBeInTheDocument();
    expect(screen.getByText('—')).toBeInTheDocument();
  });

  it('sigue la fase en vivo con cada evento', async () => {
    const { source, emit } = fakeSource(Promise.resolve({ mode: 'attentive', phase: 'Lobby' }));
    render(<DiagnosticsWindow source={source} />);
    await screen.findByText('Lobby');

    emit({ mode: 'attentive', phase: 'Matchmaking' });
    emit({ mode: 'asleep', phase: 'InProgress' });

    expect(screen.getByText('InProgress')).toBeInTheDocument();
    expect(screen.getByText('En partida (dormido)')).toBeInTheDocument();
  });

  it('si llega un evento antes que la lectura, gana el evento', async () => {
    let answer: (status: AgentStatus) => void = () => undefined;
    const { source, emit } = fakeSource(new Promise((resolve) => (answer = resolve)));
    render(<DiagnosticsWindow source={source} />);
    await act(() => Promise.resolve());

    emit({ mode: 'asleep', phase: 'InProgress' });
    await act(async () => {
      answer({ mode: 'attentive', phase: 'Lobby' });
      await Promise.resolve();
    });

    expect(screen.getByText('InProgress')).toBeInTheDocument();
  });

  it('avisa si no pudo leer el estado', async () => {
    const { source } = fakeSource(Promise.reject(new Error('sin tauri')));

    render(<DiagnosticsWindow source={source} />);

    expect(await screen.findByRole('alert')).toHaveTextContent('No se pudo leer el estado');
  });

  it('deja de escuchar al cerrarse', async () => {
    const { source, listeners } = fakeSource(Promise.resolve({ mode: 'waiting', phase: null }));
    const { unmount } = render(<DiagnosticsWindow source={source} />);
    await screen.findByText('—');

    unmount();

    expect(listeners.size).toBe(0);
  });
});
