// The material that is only offered now, worked out from the date alone, as
// Cino UI does it.

globalThis.homeVaultSeason = (() => {
  // The first day of Tết as month and day, from 2027 on.
  const FIRST = 2027;
  const TET = [[2, 6], [1, 26], [2, 13], [2, 2], [1, 23], [2, 11], [1, 31], [2, 19], [2, 8], [1, 28], [2, 15], [2, 4], [1, 24], [2, 12]];

  /** Christmas from the first of December to the sixth of January, Tết from two
   *  weeks before its first day to a week after. */
  return (now = new Date()) => {
    const [year, month, day] = [now.getFullYear(), now.getMonth(), now.getDate()];
    if (month === 11 || (month === 0 && day <= 6)) return "wool";
    const tet = TET[year - FIRST];
    if (!tet) return undefined;
    const away = (Date.UTC(year, month, day) - Date.UTC(year, tet[0] - 1, tet[1])) / 86_400_000;
    return away >= -14 && away <= 7 ? "lacquer" : undefined;
  };
})();
