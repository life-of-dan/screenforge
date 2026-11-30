import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { WindowPicker } from './WindowPicker';
import { windowAt } from './windowAt';

const top = { address: '0x1', app: 'Top', title: 'on top', x: 10, y: 10, width: 100, height: 100 };
const below = { address: '0x2', app: 'Below', title: 'under', x: 0, y: 0, width: 500, height: 500 };

const windowPicker = {
  windows: vi.fn(),
  confirm: vi.fn().mockResolvedValue(undefined),
  cancel: vi.fn(),
};

beforeEach(() => {
  vi.clearAllMocks();
  windowPicker.windows.mockResolvedValue([top, below]);
  Object.defineProperty(window, 'screenforge', {
    value: { windowPicker },
    configurable: true,
    writable: true,
  });
});

afterEach(cleanup);

describe('windowAt', () => {
  it('finds the topmost window under the pointer', () => {
    expect(windowAt([top, below], { x: 50, y: 50 })).toBe(top);
    expect(windowAt([top, below], { x: 200, y: 50 })).toBe(below);
    expect(windowAt([top, below], { x: 600, y: 50 })).toBeNull();
  });
});

describe('WindowPicker', () => {
  it('lights the window under the pointer and picks it when clicked', async () => {
    const { container } = render(<WindowPicker />);
    const cover = container.firstElementChild as HTMLElement;
    await vi.waitFor(() => {
      fireEvent.mouseMove(cover, { clientX: 50, clientY: 50 });
      expect(screen.getByText('Top')).toBeInTheDocument();
    });
    fireEvent.mouseMove(cover, { clientX: 300, clientY: 300 });
    expect(screen.getByText('Below')).toBeInTheDocument();

    fireEvent.click(cover, { clientX: 50, clientY: 50 });
    expect(windowPicker.confirm).toHaveBeenCalledWith('0x1');
  });

  it('is called off by Escape, and by a click where there is no window', async () => {
    const { container } = render(<WindowPicker />);
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(windowPicker.cancel).toHaveBeenCalledTimes(1);

    fireEvent.click(container.firstElementChild as HTMLElement, { clientX: 900, clientY: 900 });
    expect(windowPicker.cancel).toHaveBeenCalledTimes(2);
    expect(windowPicker.confirm).not.toHaveBeenCalled();
  });
});
