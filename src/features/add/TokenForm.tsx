import { useId, useState } from 'react';
import { ask, commands } from '@/lib/backend';
import { Button } from '@/ui/Button';
import { CONTROL } from '@/ui/Entry';

const WHERE: Record<string, string> = {
  'github.com': 'github.com, Settings, Developer settings, Personal access tokens',
  'huggingface.co': 'huggingface.co, Settings, Access Tokens',
};

interface TokenFormProps {
  site: string;
  hadOne: boolean;
  onSaved: () => void;
}

export function TokenForm({ site, hadOne, onSaved }: TokenFormProps) {
  const id = useId();
  const [token, setToken] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const save = () =>
    ask(commands.saveSourceToken(site, token)).then(onSaved, (error: Error) =>
      setProblem(error.message),
    );
  return (
    <div className="grid gap-2 rounded-inner bg-raised p-4">
      <label htmlFor={id} className="font-medium">
        {hadOne ? `${site} does not accept your token` : `${site} needs a token for this`}
      </label>
      <p className="text-muted">
        Make one at {WHERE[site] ?? site}. Reading is enough. It is kept in the password store of
        your system.
      </p>
      <div className="flex flex-wrap gap-2">
        <input
          id={id}
          type="password"
          value={token}
          onChange={(event) => setToken(event.target.value)}
          onKeyDown={(event) => {
            if (event.key !== 'Enter') return;
            event.preventDefault();
            void save();
          }}
          autoComplete="off"
          className={`${CONTROL} min-w-48 flex-1 bg-high!`}
        />
        <Button onClick={() => void save()} disabled={!token.trim()} className="bg-high!">
          Save
        </Button>
      </div>
      {problem && (
        <p role="alert" className="text-fail">
          {problem}
        </p>
      )}
    </div>
  );
}
