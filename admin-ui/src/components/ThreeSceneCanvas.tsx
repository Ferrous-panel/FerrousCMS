import { useEffect, useRef } from 'react';
import { mountThreeScene, Scene3DPreset } from '../lib/threeEngine';

export interface ThreeSceneCanvasProps {
  preset?: Scene3DPreset;
  primaryColor?: string;
  accentColor?: string;
  bgColor?: string;
  speed?: number;
  wireframe?: boolean;
  interactive?: boolean;
  className?: string;
  height?: number | string;
}

export function ThreeSceneCanvas({
  preset = 'metallic_torus',
  primaryColor = '#D94E14',
  accentColor = '#F59E0B',
  bgColor = '#111318',
  speed = 0.6,
  wireframe = false,
  interactive = true,
  className = '',
  height = 280,
}: ThreeSceneCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const handle = mountThreeScene(canvas, {
      preset,
      primaryColor,
      accentColor,
      bgColor,
      speed,
      wireframe,
      interactive,
    });
    return () => {
      handle.destroy();
    };
  }, [preset, primaryColor, accentColor, bgColor, speed, wireframe, interactive]);

  return (
    <div
      className={`relative w-full overflow-hidden ${className}`}
      style={{
        height: typeof height === 'number' ? `${height}px` : height,
        backgroundColor: bgColor,
      }}
    >
      <canvas ref={canvasRef} className="block w-full h-full" aria-hidden="true" />
    </div>
  );
}
