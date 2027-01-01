// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import type { ComponentProps, CSSProperties } from 'react';

interface ProgressTrackProps extends ComponentProps<'div'> {
  /** Null while nobody can know it: then the bar sweeps */
  percent: number | null;
}

/** The thin bar of a job under way */
export function ProgressTrack({ percent, ...rest }: ProgressTrackProps) {
  const style = percent === null ? undefined : ({ '--progress': percent / 100 } as CSSProperties);

  return (
    <div className="progress-track" {...rest}>
      <div className={`progress-track__fill${percent === null ? ' is-indeterminate' : ''}`} style={style} />
    </div>
  );
}
