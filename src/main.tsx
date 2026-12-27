import '@fontsource-variable/saira/wdth.css';
import './styles/app.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './app/App';
import { commands, events } from './lib/backend';
import type { Shape } from './lib/bindings';
import { connect } from './lib/store';

const root = document.getElementById('root');
if (!root) throw new Error('The page has no root element.');

createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);

const wear = (shape: Shape) => {
  document.documentElement.dataset.shape = shape;
};
void events.shapeChanged.listen((event) => wear(event.payload));

void Promise.allSettled([connect(), commands.windowShape().then(wear)]).then(() =>
  commands.windowReady(),
);
