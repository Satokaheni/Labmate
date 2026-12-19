import { Frame } from './shell/Frame';
import { Mark } from './shell/Mark';

export function App() {
  return (
    <Frame
      sidebar={
        <div className="brand">
          <Mark size={20} />
          <span>Labmate</span>
        </div>
      }
    />
  );
}
