export function describeOverlayVectorDeltas(before, after) {
  const afterByRelationId = new Map(
    after.map((vector) => [vector.relationKey, vector])
  );
  return before.map((vector) => {
    const next = afterByRelationId.get(vector.relationKey);
    if (!next) {
      throw new Error(
        `Tracked Surface relation disappeared while measuring scroll: ${vector.relationKey}`
      );
    }
    return {
      relationKey: vector.relationKey,
      itemCenterDelta: centerDelta(vector.itemGeometry, next.itemGeometry),
      popupCenterDelta: centerDelta(
        vector.tooltipGeometry,
        next.tooltipGeometry
      ),
      relativeVectorDelta: {
        left: next.left - vector.left,
        top: next.top - vector.top
      }
    };
  });
}

function centerDelta(before, after) {
  return {
    left: after.left + after.width / 2 - (before.left + before.width / 2),
    top: after.top + after.height / 2 - (before.top + before.height / 2)
  };
}

export function centerVector(source, target) {
  return {
    left:
      target.geometry.left +
      target.geometry.width / 2 -
      (source.geometry.left + source.geometry.width / 2),
    top:
      target.geometry.top +
      target.geometry.height / 2 -
      (source.geometry.top + source.geometry.height / 2)
  };
}

export function centerDistanceSquared(source, target) {
  const vector = centerVector(source, target);
  return vector.left * vector.left + vector.top * vector.top;
}

export function solveAssignment(costMatrix) {
  const size = costMatrix.length;
  if (size === 0 || costMatrix.some((row) => row.length !== size)) {
    return { assignment: [], cost: Infinity };
  }
  const rowPotential = Array(size + 1).fill(0);
  const columnPotential = Array(size + 1).fill(0);
  const matchedRowByColumn = Array(size + 1).fill(0);
  const predecessor = Array(size + 1).fill(0);

  for (let row = 1; row <= size; row += 1) {
    matchedRowByColumn[0] = row;
    const minimumReducedCost = Array(size + 1).fill(Infinity);
    const usedColumn = Array(size + 1).fill(false);
    let column = 0;
    do {
      usedColumn[column] = true;
      const activeRow = matchedRowByColumn[column];
      let delta = Infinity;
      let nextColumn = 0;
      for (let candidate = 1; candidate <= size; candidate += 1) {
        if (usedColumn[candidate]) continue;
        const edgeCost = costMatrix[activeRow - 1][candidate - 1];
        const reducedCost =
          edgeCost - rowPotential[activeRow] - columnPotential[candidate];
        if (reducedCost < minimumReducedCost[candidate]) {
          minimumReducedCost[candidate] = reducedCost;
          predecessor[candidate] = column;
        }
        if (minimumReducedCost[candidate] < delta) {
          delta = minimumReducedCost[candidate];
          nextColumn = candidate;
        }
      }
      if (!Number.isFinite(delta)) {
        return { assignment: [], cost: Infinity };
      }
      for (let candidate = 0; candidate <= size; candidate += 1) {
        if (usedColumn[candidate]) {
          rowPotential[matchedRowByColumn[candidate]] += delta;
          columnPotential[candidate] -= delta;
        } else {
          minimumReducedCost[candidate] -= delta;
        }
      }
      column = nextColumn;
    } while (matchedRowByColumn[column] !== 0);

    do {
      const previousColumn = predecessor[column];
      matchedRowByColumn[column] = matchedRowByColumn[previousColumn];
      column = previousColumn;
    } while (column !== 0);
  }

  const assignment = Array(size).fill(-1);
  for (let column = 1; column <= size; column += 1) {
    assignment[matchedRowByColumn[column] - 1] = column - 1;
  }
  const cost = assignment.reduce(
    (total, column, row) => total + costMatrix[row][column],
    0
  );
  return { assignment, cost };
}

export function maxVectorDelta(before, after) {
  if (before.length === 0 || before.length !== after.length) return Infinity;
  const afterByRelationId = new Map(
    after.map((vector) => [vector.relationKey, vector])
  );
  return Math.max(
    ...before.map((vector) => {
      const next = afterByRelationId.get(vector.relationKey);
      if (!next) return Infinity;
      return Math.max(
        Math.abs(vector.left - next.left),
        Math.abs(vector.top - next.top)
      );
    })
  );
}
